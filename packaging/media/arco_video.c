// SPDX-License-Identifier: LGPL-2.1-or-later
// Private ABI. Only this translation unit sees FFmpeg structs. A decoder, its
// file and the borrowed planes always stay on the same worker thread.
#define _FILE_OFFSET_BITS 64
#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <math.h>
#include <stdio.h>
#include <string.h>
#include <libavformat/avformat.h>
#include <libavcodec/avcodec.h>
#include <libavutil/display.h>
#include <libavutil/imgutils.h>
#include <libavutil/pixdesc.h>

#ifdef _WIN32
#define API __declspec(dllexport)
#define fseeko _fseeki64
#define ftello _ftelli64
#else
#define API __attribute__((visibility("default")))
#endif

typedef struct {
    int64_t pts_us, duration_us;
    int32_t width, height, chroma_width, chroma_height;
    int32_t matrix, full, quarter_turns, chroma_location;
    float aspect;
} FrameInfo;

typedef struct {
    FILE *file;
    AVIOContext *io;
    AVFormatContext *format;
    AVCodecContext *codec;
    AVPacket *packet;
    AVFrame *frame;
    AVFrame *held;
    AVStream *stream;
    int64_t origin, estimate_us;
    int draining, turns;
} Decoder;

static int read_local(void *opaque, uint8_t *data, int size) {
    FILE *file = opaque;
    size_t n = fread(data, 1, size, file);
    return n ? (int)n : ferror(file) ? AVERROR(EIO) : AVERROR_EOF;
}

static int64_t seek_local(void *opaque, int64_t pos, int whence) {
    FILE *file = opaque;
    whence &= ~AVSEEK_FORCE;
    if (whence == AVSEEK_SIZE) {
        int64_t old = ftello(file);
        if (old < 0 || fseeko(file, 0, SEEK_END)) return AVERROR(EIO);
        int64_t end = ftello(file);
        return fseeko(file, old, SEEK_SET) ? AVERROR(EIO) : end;
    }
    return fseeko(file, pos, whence) ? AVERROR(EIO) : ftello(file);
}

API void arco_video_close(Decoder *d) {
    if (!d) return;
    av_frame_free(&d->frame);
    av_frame_free(&d->held);
    av_packet_free(&d->packet);
    avcodec_free_context(&d->codec);
    avformat_close_input(&d->format);
    if (d->io) av_freep(&d->io->buffer);
    avio_context_free(&d->io);
    if (d->file) fclose(d->file);
    av_free(d);
}

static int init_decoder(Decoder *d, const void *path, FrameInfo *info) {
#ifdef _WIN32
    d->file = _wfopen(path, L"rb");
#else
    d->file = fopen(path, "rb");
#endif
    if (!d->file) return AVERROR(errno);
    uint8_t *buffer = av_malloc(65536);
    if (!buffer) return AVERROR(ENOMEM);
    d->io = avio_alloc_context(buffer, 65536, 0, d->file, read_local, NULL, seek_local);
    if (!d->io) { av_free(buffer); return AVERROR(ENOMEM); }
    d->format = avformat_alloc_context();
    d->packet = av_packet_alloc();
    d->frame = av_frame_alloc();
    d->held = av_frame_alloc();
    if (!d->format || !d->packet || !d->frame || !d->held) return AVERROR(ENOMEM);
    d->format->pb = d->io;
    d->format->flags |= AVFMT_FLAG_CUSTOM_IO;
    d->format->max_streams = 64;
    d->format->probesize = 4 * 1024 * 1024;
    d->format->max_analyze_duration = 2 * AV_TIME_BASE;
    int ret = avformat_open_input(&d->format, NULL, NULL, NULL);
    if (ret < 0) return ret;
    for (unsigned i = 0; i < d->format->nb_streams; ++i) {
        AVStream *s = d->format->streams[i];
        if (s->codecpar->codec_type != AVMEDIA_TYPE_VIDEO ||
            (s->disposition & AV_DISPOSITION_ATTACHED_PIC)) {
            s->discard = AVDISCARD_ALL;
            continue;
        }
        if (!d->stream || (s->disposition & AV_DISPOSITION_DEFAULT)) d->stream = s;
    }
    AVStream *s = d->stream;
    if (!s) return AVERROR_STREAM_NOT_FOUND;
    for (unsigned i = 0; i < d->format->nb_streams; ++i)
        if (d->format->streams[i] != s) d->format->streams[i]->discard = AVDISCARD_ALL;
    AVCodecParameters *p = s->codecpar;
    if (!p->width || !p->height || p->codec_id == AV_CODEC_ID_NONE) {
        ret = avformat_find_stream_info(d->format, NULL);
        if (ret < 0) return ret;
    }
    const AVCodec *decoder = avcodec_find_decoder(p->codec_id);
    if (!decoder) return AVERROR_DECODER_NOT_FOUND;
    if (p->width <= 0 || p->height <= 0 || p->width > 8192 || p->height > 8192 ||
        av_image_check_size2(p->width, p->height, 4096 * 2304, AV_PIX_FMT_NONE, 0, NULL) < 0)
        return AVERROR(EINVAL);

    d->codec = avcodec_alloc_context3(decoder);
    if (!d->codec) return AVERROR(ENOMEM);
    ret = avcodec_parameters_to_context(d->codec, p);
    if (ret < 0) return ret;
    d->codec->pkt_timebase = s->time_base;
    d->codec->thread_count = 2;
    d->codec->max_pixels = 4096 * 2304;
    ret = avcodec_open2(d->codec, decoder, NULL);
    if (ret < 0) return ret;

    const AVPacketSideData *matrix = av_packet_side_data_get(
        p->coded_side_data, p->nb_coded_side_data, AV_PKT_DATA_DISPLAYMATRIX);
    if (matrix && matrix->size >= 9 * sizeof(int32_t)) {
        double angle = av_display_rotation_get((const int32_t *)matrix->data);
        if (isfinite(angle)) d->turns = ((int)lround(-angle / 90.0) + 4) % 4;
    }
    // Use presentation timestamps after the demuxer's edit-list processing.
    d->origin = d->format->start_time == AV_NOPTS_VALUE ? 0 :
        av_rescale_q(d->format->start_time, AV_TIME_BASE_Q, s->time_base);
    info->width = p->width;
    info->height = p->height;
    info->duration_us = s->duration > 0 ?
        av_rescale_q(s->duration, s->time_base, AV_TIME_BASE_Q) : d->format->duration;
    return 0;
}

API int arco_video_open_v1(const void *path, Decoder **out, FrameInfo *info, size_t size) {
    if (size != sizeof(*info)) return AVERROR(EINVAL);
    av_log_set_level(AV_LOG_ERROR);
    Decoder *d = av_mallocz(sizeof(*d));
    if (!d) return AVERROR(ENOMEM);
    int ret = init_decoder(d, path, info);
    if (ret < 0) arco_video_close(d);
    else *out = d;
    return ret;
}

// Return the indexed seek point in presentation time. The index can be
// sparse or missing, so this is only a hint for coalescing slider gestures.
API int64_t arco_video_keyframe(Decoder *d, int64_t us) {
    int64_t ts = av_rescale_q_rnd(us, AV_TIME_BASE_Q, d->stream->time_base, AV_ROUND_DOWN);
    const AVIndexEntry *entry = avformat_index_get_entry_from_timestamp(
        d->stream, av_sat_add64(ts, d->origin), AVSEEK_FLAG_BACKWARD);
    if (!entry) return AV_NOPTS_VALUE;
    return av_rescale_q(av_sat_sub64(entry->timestamp, d->origin), d->stream->time_base, AV_TIME_BASE_Q);
}

API int arco_video_seek(Decoder *d, int64_t us) {
    int64_t ts = av_rescale_q_rnd(us, AV_TIME_BASE_Q, d->stream->time_base, AV_ROUND_DOWN);
    int ret = av_seek_frame(d->format, d->stream->index, av_sat_add64(ts, d->origin), AVSEEK_FLAG_BACKWARD);
    if (ret < 0) return ret;
    avcodec_flush_buffers(d->codec);
    av_packet_unref(d->packet);
    av_frame_unref(d->frame);
    av_frame_unref(d->held);
    d->estimate_us = us;
    d->draining = 0;
    return 0;
}

static int describe(Decoder *d, FrameInfo *info) {
    AVFrame *f = d->frame;
    const AVPixFmtDescriptor *fmt = av_pix_fmt_desc_get(f->format);
    if (!fmt || !(fmt->flags & AV_PIX_FMT_FLAG_PLANAR) ||
        (fmt->flags & (AV_PIX_FMT_FLAG_RGB | AV_PIX_FMT_FLAG_HWACCEL)) ||
        fmt->nb_components != 3 || f->color_trc == AVCOL_TRC_SMPTE2084 ||
        f->color_trc == AVCOL_TRC_ARIB_STD_B67 || (f->flags & AV_FRAME_FLAG_INTERLACED))
        return AVERROR(ENOSYS);
    for (int i = 0; i < 3; ++i) {
        if (fmt->comp[i].plane != i || fmt->comp[i].depth != 8 || fmt->comp[i].step != 1 ||
            !f->data[i]) return AVERROR(ENOSYS);
    }
    info->width = f->width;
    info->height = f->height;
    info->chroma_width = AV_CEIL_RSHIFT(f->width, fmt->log2_chroma_w);
    info->chroma_height = AV_CEIL_RSHIFT(f->height, fmt->log2_chroma_h);
    info->matrix = f->colorspace == AVCOL_SPC_BT709 ||
        (f->colorspace == AVCOL_SPC_UNSPECIFIED && (f->width >= 1280 || f->height > 576)) ? 709 : 601;
    if (f->colorspace == AVCOL_SPC_BT2020_NCL) info->matrix = 2020;
    info->full = f->color_range == AVCOL_RANGE_JPEG || !strncmp(fmt->name, "yuvj", 4);
    info->quarter_turns = d->turns;
    info->chroma_location = f->chroma_location;
    AVRational sar = av_guess_sample_aspect_ratio(d->format, d->stream, f);
    double ratio = (double)f->width / f->height;
    if (sar.num > 0 && sar.den > 0) ratio *= av_q2d(sar);
    info->aspect = (float)(d->turns % 2 ? 1.0 / ratio : ratio);
    int64_t pts = f->best_effort_timestamp;
    if (pts == AV_NOPTS_VALUE) pts = f->pts;
    info->pts_us = pts == AV_NOPTS_VALUE ? d->estimate_us :
        av_rescale_q(av_sat_sub64(pts, d->origin), d->stream->time_base, AV_TIME_BASE_Q);
    info->duration_us = av_rescale_q(f->duration, d->stream->time_base, AV_TIME_BASE_Q);
    if (info->duration_us <= 0) {
        AVRational fps = av_guess_frame_rate(d->format, d->stream, f);
        info->duration_us = fps.num > 0 && fps.den > 0 ?
            av_rescale_q(1, av_inv_q(fps), AV_TIME_BASE_Q) : 33333;
    }
    d->estimate_us = av_sat_add64(info->pts_us, info->duration_us);
    return 1;
}

// One packet per call lets the worker cancel obsolete seeks between packets.
// 0 = EOF, 1 = frame, 2 = more input. Receive until EAGAIN before sending.
API int arco_video_step(Decoder *d, FrameInfo *info) {
    int ret = avcodec_receive_frame(d->codec, d->frame);
    if (ret == 0) return describe(d, info);
    if (ret == AVERROR_EOF) return 0;
    if (ret != AVERROR(EAGAIN) || d->draining) return ret;
    ret = av_read_frame(d->format, d->packet);
    if (ret == AVERROR_EOF) {
        d->draining = 1;
        ret = avcodec_send_packet(d->codec, NULL);
    } else if (ret >= 0) {
        if (d->packet->stream_index == d->stream->index)
            ret = avcodec_send_packet(d->codec, d->packet);
        av_packet_unref(d->packet);
    }
    return ret < 0 ? ret : 2;
}

static int copy_planes(AVFrame *f, uint8_t *dst, size_t bytes) {
    if (!f->data[0] || bytes > INT_MAX) return AVERROR(EINVAL);
    // av_image_copy_to_buffer handles padding, negative strides and odd sizes.
    return av_image_copy_to_buffer(dst, (int)bytes, (const uint8_t *const *)f->data,
        f->linesize, f->format, f->width, f->height, 1);
}

API int arco_video_copy(Decoder *d, uint8_t *dst, size_t bytes) {
    return copy_planes(d->frame, dst, bytes);
}

// During a seek, keep the latest frame preceding the target by reference.
// Reading the following PTS determines its actual display interval (VFR).
// Only that final frame ever needs to be copied at full resolution.
API int arco_video_copy_held(Decoder *d, uint8_t *dst, size_t bytes) {
    int ret = copy_planes(d->held, dst, bytes);
    av_frame_unref(d->held);
    return ret;
}

API int arco_video_sample(Decoder *d, uint8_t *dst, size_t bytes, int step) {
    AVFrame *f = d->frame;
    if (step < 1 || step > 8192 || !f->data[0] || bytes > INT_MAX)
        return AVERROR(EINVAL);
    const AVPixFmtDescriptor *fmt = av_pix_fmt_desc_get(f->format);
    // Only 8-bit planar frames accepted by describe() reach this call.
    if (!fmt) return AVERROR(EINVAL);
    size_t written = 0;
    for (int i = 0; i < 3; ++i) {
        int width = i ? AV_CEIL_RSHIFT(f->width, fmt->log2_chroma_w) : f->width;
        int height = i ? AV_CEIL_RSHIFT(f->height, fmt->log2_chroma_h) : f->height;
        size_t columns = (width + step - 1) / step;
        if (columns * ((height + step - 1) / step) > bytes - written)
            return AVERROR(EINVAL);
        for (int y = 0; y < height; y += step) {
            int row = FFMIN(y + step / 2, height - 1);
            const uint8_t *src = f->data[i] + (ptrdiff_t)row * f->linesize[i];
            if (step == 1) {
                memcpy(dst + written, src, width);
                written += width;
            } else {
                for (int x = 0; x < width; x += step)
                    dst[written++] = src[FFMIN(x + step / 2, width - 1)];
            }
        }
    }
    av_frame_unref(d->held);
    av_frame_move_ref(d->held, f);
    return (int)written;
}

API void arco_video_error(int code, char *dst, size_t len) {
    if (code == AVERROR(ENOSYS))
        snprintf(dst, len, "Unsupported video format (use 8-bit SDR progressive YUV)");
    else av_strerror(code, dst, len);
}
