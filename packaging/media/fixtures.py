"""Generate local video test inputs. Only this development tool needs ffmpeg."""
from pathlib import Path
import subprocess
import sys
import wave

out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)


def generate(name, source, *options):
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", source,
                    *options, "-an", str(out / name)], check=True)


avc = ["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-g", "120"]
generate("bench.mp4", "testsrc2=size=1920x1080:rate=60:duration=5",
         *avc, "-keyint_min", "120", "-sc_threshold", "0", "-bf", "3", "-pix_fmt", "yuv420p")
generate("vfr.mp4", "testsrc2=size=640x360:rate=60:duration=4",
         "-vf", "select='if(lt(t,2),not(mod(n,4)),1)'", "-fps_mode", "vfr",
         *avc, "-pix_fmt", "yuv420p")
generate("红 色.mp4", "color=c=red:s=640x360:r=30:d=1", *avc, "-pix_fmt", "yuv420p")
for name, codec in [("h264.mov", "libx264"), ("h264.mkv", "libx264"),
                    ("vp8.webm", "libvpx"), ("vp9.webm", "libvpx-vp9"),
                    ("hevc.mp4", "libx265"), ("mpeg4.avi", "mpeg4"), ("mjpeg.avi", "mjpeg")]:
    generate(name, "testsrc2=size=320x180:rate=24:duration=1", "-c:v", codec, "-threads", "2")

# A long, silent project for exercising the real editor transport and audio
# device. Keep the 2 s GOPs and avoid duplicating the source in the test code.
if "--editor" in sys.argv[2:]:
    project = out / "playing"
    (project / "Arcade").mkdir(parents=True, exist_ok=True)
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-stream_loop", "11", "-i",
                    str(out / "bench.mp4"), "-c", "copy", str(project / "background.mp4")],
                   check=True)
    (project / "Arcade/Project.arcade").write_text(
        '{"Title":"Playing seek test","LastWorkingDifficulty":2,"BaseBpm":120,'
        '"VideoBackground":{"Enabled":true,"Path":"background.mp4","FollowRate":true}}',
        encoding="utf-8")
    (project / "2.aff").write_text("AudioOffset:0\n-\ntiming(0,120.00,4.00);\n", encoding="utf-8")
    with wave.open(str(project / "base.wav"), "wb") as audio:
        audio.setparams((1, 2, 48000, 0, "NONE", "not compressed"))
        audio.writeframes(bytes(60 * 48000 * 2))
