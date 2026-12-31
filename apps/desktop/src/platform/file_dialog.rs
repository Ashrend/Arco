//! Native file and folder dialogs decoupled from winit window event callbacks.
//!
//! On Windows, dialogs run on a dedicated STA COM thread using the Common Item Dialog
//! (`IFileOpenDialog` / `IFileSaveDialog`) with `GetOptions()` preserved and
//! `FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | FOS_PATHMUSTEXIST` applied, avoiding
//! `WndProc` re-entrancy and preventing Shell folder pickers from enumerating archive
//! files in directories such as `Downloads` as browsable folders.
use std::{path::PathBuf, sync::Arc};
use winit::window::Window;

#[derive(Clone, Debug)]
pub(super) struct FileFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

impl FileFilter {
    pub(super) fn new(name: &str, extensions: &[&str]) -> Self {
        Self {
            name: name.to_owned(),
            extensions: extensions.iter().map(|ext| (*ext).to_owned()).collect(),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) enum DialogRequest {
    PickFolder {
        title: String,
        directory: Option<PathBuf>,
    },
    PickFile {
        title: String,
        directory: Option<PathBuf>,
        filters: Vec<FileFilter>,
    },
    SaveFile {
        title: String,
        directory: Option<PathBuf>,
        file_name: Option<String>,
        filters: Vec<FileFilter>,
    },
}

pub(super) enum DialogPurpose {
    OpenProject,
    PickSkinFolder,
    PickVideoBackground { root: PathBuf },
    ImportRadialMenu,
    ExportRadialMenu,
    ExportSonglist { data: Vec<u8> },
}

pub(super) struct ActiveFileDialog {
    purpose: Option<DialogPurpose>,
    #[cfg(windows)]
    receiver: std::sync::mpsc::Receiver<Option<PathBuf>>,
    #[cfg(not(windows))]
    pending: Option<DialogRequest>,
}

impl ActiveFileDialog {
    pub(super) fn start(
        window: &Arc<Window>,
        request: DialogRequest,
        purpose: DialogPurpose,
    ) -> Self {
        #[cfg(windows)]
        {
            use std::sync::mpsc;
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

            let owner = window
                .window_handle()
                .ok()
                .and_then(|handle| match handle.as_raw() {
                    RawWindowHandle::Win32(win32) => Some(win32.hwnd.get() as usize),
                    _ => None,
                })
                .unwrap_or(0);
            let (sender, receiver) = mpsc::sync_channel(1);
            let wake_window = Arc::clone(window);
            let spawn = std::thread::Builder::new()
                .name("file-dialog".into())
                .spawn(move || {
                    let result = win32::run_dialog(owner, &request);
                    let _ = sender.send(result);
                    wake_window.request_redraw();
                });
            if let Err(error) = spawn {
                eprintln!("无法启动文件对话框线程。{error}");
            }
            Self {
                purpose: Some(purpose),
                receiver,
            }
        }
        #[cfg(not(windows))]
        {
            window.request_redraw();
            Self {
                purpose: Some(purpose),
                pending: Some(request),
            }
        }
    }

    pub(super) fn poll(
        &mut self,
        #[allow(unused_variables)] window: &Window,
    ) -> Option<(DialogPurpose, Option<PathBuf>)> {
        #[cfg(windows)]
        {
            use std::sync::mpsc::TryRecvError;
            match self.receiver.try_recv() {
                Ok(path) => Some((self.purpose.take()?, path)),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some((self.purpose.take()?, None)),
            }
        }
        #[cfg(not(windows))]
        {
            let request = self.pending.take()?;
            let path = run_rfd(window, request);
            Some((self.purpose.take()?, path))
        }
    }
}

#[cfg(not(windows))]
fn run_rfd(window: &Window, request: DialogRequest) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new().set_parent(window);
    match request {
        DialogRequest::PickFolder { title, directory } => {
            dialog = dialog.set_title(&title);
            if let Some(dir) = directory {
                dialog = dialog.set_directory(dir);
            }
            dialog.pick_folder()
        }
        DialogRequest::PickFile {
            title,
            directory,
            filters,
        } => {
            dialog = dialog.set_title(&title);
            if let Some(dir) = directory {
                dialog = dialog.set_directory(dir);
            }
            for filter in &filters {
                let exts: Vec<&str> = filter.extensions.iter().map(String::as_str).collect();
                dialog = dialog.add_filter(&filter.name, &exts);
            }
            dialog.pick_file()
        }
        DialogRequest::SaveFile {
            title,
            directory,
            file_name,
            filters,
        } => {
            dialog = dialog.set_title(&title);
            if let Some(dir) = directory {
                dialog = dialog.set_directory(dir);
            }
            if let Some(name) = file_name {
                dialog = dialog.set_file_name(&name);
            }
            for filter in &filters {
                let exts: Vec<&str> = filter.extensions.iter().map(String::as_str).collect();
                dialog = dialog.add_filter(&filter.name, &exts);
            }
            dialog.save_file()
        }
    }
}

#[cfg(windows)]
mod win32 {
    #![allow(non_snake_case)]

    use super::{DialogRequest, FileFilter};
    use std::{
        ffi::{OsStr, OsString, c_void},
        mem::MaybeUninit,
        os::windows::ffi::{OsStrExt, OsStringExt},
        path::{Path, PathBuf},
        ptr,
    };
    use windows_sys::{
        Win32::{
            Foundation::HWND,
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
            },
            UI::Shell::{
                Common::COMDLG_FILTERSPEC, FDAP, FILEOPENDIALOGOPTIONS, FOS_FILEMUSTEXIST,
                FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST,
                FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, SHCreateItemFromParsingName,
                SIGDN, SIGDN_FILESYSPATH,
            },
        },
        core::{GUID, HRESULT, PCWSTR, PWSTR},
    };

    const IID_FILE_OPEN_DIALOG: GUID = GUID::from_u128(0xd57c7288_d4ad_4768_be02_9d969532d960);
    const IID_FILE_SAVE_DIALOG: GUID = GUID::from_u128(0x84bccd23_5fde_4cdb_aea4_af64b83d78ab);
    const IID_SHELL_ITEM: GUID = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);

    fn check(hr: HRESULT) -> Result<(), HRESULT> {
        if hr >= 0 { Ok(()) } else { Err(hr) }
    }

    pub(super) fn to_wide(value: &OsStr) -> Vec<u16> {
        value.encode_wide().chain(std::iter::once(0)).collect()
    }

    pub(super) fn filter_pattern(extensions: &[String]) -> String {
        let mut pattern = String::new();
        for (index, ext) in extensions.iter().enumerate() {
            if index > 0 {
                pattern.push(';');
            }
            pattern.push_str("*.");
            pattern.push_str(ext.trim_start_matches('.'));
        }
        pattern
    }

    pub(super) fn merge_options(
        existing: FILEOPENDIALOGOPTIONS,
        request: &DialogRequest,
    ) -> FILEOPENDIALOGOPTIONS {
        let base = existing | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | FOS_PATHMUSTEXIST;
        match request {
            DialogRequest::PickFolder { .. } => base | FOS_PICKFOLDERS,
            DialogRequest::PickFile { .. } => base | FOS_FILEMUSTEXIST,
            DialogRequest::SaveFile { .. } => base | FOS_OVERWRITEPROMPT,
        }
    }

    struct ComGuard;

    impl ComGuard {
        fn enter() -> Result<Self, HRESULT> {
            // SAFETY: Initializes a private STA COM apartment on this worker thread.
            check(unsafe {
                CoInitializeEx(
                    ptr::null(),
                    (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
                )
            })?;
            Ok(Self)
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            // SAFETY: Balances the successful CoInitializeEx on the same thread.
            unsafe { CoUninitialize() };
        }
    }

    struct CoTaskMemStr(PWSTR);

    impl Drop for CoTaskMemStr {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: Pointer was allocated by IShellItem::GetDisplayName via COM allocator.
                unsafe { CoTaskMemFree(self.0.cast()) };
            }
        }
    }

    #[repr(C)]
    struct Interface<T> {
        vtable: *const T,
    }

    #[repr(C)]
    struct IUnknownV {
        _query_interface: usize,
        _add_ref: usize,
        release: unsafe extern "system" fn(this: *mut c_void) -> u32,
    }

    #[repr(C)]
    struct IShellItemV {
        base: IUnknownV,
        _bind_to_handler: usize,
        _get_parent: usize,
        get_display_name: unsafe extern "system" fn(
            this: *mut c_void,
            sigdnname: SIGDN,
            ppszname: *mut PWSTR,
        ) -> HRESULT,
        _get_attributes: usize,
        _compare: usize,
    }

    #[repr(transparent)]
    struct ShellItem(*mut Interface<IShellItemV>);

    impl ShellItem {
        fn from_path(path: &Path) -> Option<Self> {
            let simplified = dunce::simplified(path);
            let wide = to_wide(simplified.as_os_str());
            let mut raw = MaybeUninit::<*mut c_void>::uninit();
            // SAFETY: `wide` is a valid null-terminated UTF-16 string and `raw` receives a new
            // owning IShellItem reference on success.
            let hr = unsafe {
                SHCreateItemFromParsingName(
                    wide.as_ptr(),
                    ptr::null_mut(),
                    &IID_SHELL_ITEM,
                    raw.as_mut_ptr(),
                )
            };
            if hr >= 0 {
                // SAFETY: Successful SHCreateItemFromParsingName initialized `raw`.
                let ptr = unsafe { raw.assume_init() };
                (!ptr.is_null()).then_some(Self(ptr.cast()))
            } else {
                None
            }
        }

        fn filesystem_path(&self) -> Result<PathBuf, HRESULT> {
            let mut raw = MaybeUninit::<PWSTR>::uninit();
            // SAFETY: `self.0` is a valid COM IShellItem pointer with standard vtable layout.
            unsafe {
                let vtbl = &*(*self.0).vtable;
                check((vtbl.get_display_name)(
                    self.0.cast(),
                    SIGDN_FILESYSPATH,
                    raw.as_mut_ptr(),
                ))?;
                let wide = CoTaskMemStr(raw.assume_init());
                let mut len = 0usize;
                while *wide.0.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(wide.0, len);
                Ok(PathBuf::from(OsString::from_wide(slice)))
            }
        }
    }

    impl Drop for ShellItem {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: Releases the owned IShellItem reference.
                unsafe {
                    let vtbl = &*(*self.0).vtable;
                    (vtbl.base.release)(self.0.cast());
                }
            }
        }
    }

    #[repr(C)]
    struct IModalWindowV {
        base: IUnknownV,
        show: unsafe extern "system" fn(this: *mut c_void, owner: HWND) -> HRESULT,
    }

    #[repr(C)]
    struct IFileDialogV {
        base: IModalWindowV,
        set_file_types: unsafe extern "system" fn(
            this: *mut c_void,
            cfiletypes: u32,
            rgfilterspec: *const COMDLG_FILTERSPEC,
        ) -> HRESULT,
        _set_file_type_index: usize,
        _get_file_type_index: usize,
        _advise: usize,
        _unadvise: usize,
        set_options:
            unsafe extern "system" fn(this: *mut c_void, fos: FILEOPENDIALOGOPTIONS) -> HRESULT,
        get_options: unsafe extern "system" fn(
            this: *mut c_void,
            pfos: *mut FILEOPENDIALOGOPTIONS,
        ) -> HRESULT,
        _set_default_folder: usize,
        set_folder: unsafe extern "system" fn(this: *mut c_void, psi: *mut c_void) -> HRESULT,
        _get_folder: usize,
        _get_current_selection: usize,
        set_file_name: unsafe extern "system" fn(this: *mut c_void, pszname: PCWSTR) -> HRESULT,
        _get_file_name: usize,
        set_title: unsafe extern "system" fn(this: *mut c_void, psztitle: PCWSTR) -> HRESULT,
        _set_ok_button_label: usize,
        _set_file_name_label: usize,
        get_result: unsafe extern "system" fn(this: *mut c_void, ppsi: *mut ShellItem) -> HRESULT,
        _add_place:
            unsafe extern "system" fn(this: *mut c_void, psi: *mut c_void, fdap: FDAP) -> HRESULT,
        set_default_extension:
            unsafe extern "system" fn(this: *mut c_void, pszdefaultextension: PCWSTR) -> HRESULT,
        _close: usize,
        _set_client_guid: usize,
        _clear_client_data: usize,
        _set_filter: usize,
    }

    struct FileDialogCom(*mut Interface<IFileDialogV>);

    impl FileDialogCom {
        fn create(save: bool) -> Result<Self, HRESULT> {
            let (clsid, iid) = if save {
                (&FileSaveDialog, &IID_FILE_SAVE_DIALOG)
            } else {
                (&FileOpenDialog, &IID_FILE_OPEN_DIALOG)
            };
            let mut raw = MaybeUninit::<*mut c_void>::uninit();
            // SAFETY: COM STA is initialized by ComGuard; both IFileOpenDialog and
            // IFileSaveDialog inherit from IFileDialog as their vtable prefix.
            check(unsafe {
                CoCreateInstance(
                    clsid,
                    ptr::null_mut(),
                    CLSCTX_INPROC_SERVER,
                    iid,
                    raw.as_mut_ptr(),
                )
            })?;
            // SAFETY: CoCreateInstance succeeded and initialized `raw`.
            Ok(Self(unsafe { raw.assume_init() }.cast()))
        }

        fn vtbl(&self) -> &IFileDialogV {
            // SAFETY: `self.0` is a live COM object with valid IFileDialog vtable.
            unsafe { &*(*self.0).vtable }
        }

        fn apply_options(&self, request: &DialogRequest) -> Result<(), HRESULT> {
            let mut current: FILEOPENDIALOGOPTIONS = 0;
            // SAFETY: `self.0` is live and `current` is writable.
            check(unsafe { (self.vtbl().get_options)(self.0.cast(), &mut current) })?;
            let updated = merge_options(current, request);
            // SAFETY: `self.0` is live and `updated` combines valid FOS flags.
            check(unsafe { (self.vtbl().set_options)(self.0.cast(), updated) })
        }

        fn set_title(&self, title: &str) -> Result<(), HRESULT> {
            let wide = to_wide(OsStr::new(title));
            // SAFETY: `wide` is null-terminated for the duration of SetTitle.
            check(unsafe { (self.vtbl().set_title)(self.0.cast(), wide.as_ptr()) })
        }

        fn set_folder(&self, directory: &Path) -> Result<(), HRESULT> {
            if let Some(item) = ShellItem::from_path(directory) {
                // SAFETY: `item.0` is a valid IShellItem pointer for the duration of SetFolder.
                check(unsafe { (self.vtbl().set_folder)(self.0.cast(), item.0.cast()) })?;
            }
            Ok(())
        }

        fn set_file_name(&self, name: &str) -> Result<(), HRESULT> {
            let wide = to_wide(OsStr::new(name));
            // SAFETY: `wide` is null-terminated for the duration of SetFileName.
            check(unsafe { (self.vtbl().set_file_name)(self.0.cast(), wide.as_ptr()) })
        }

        fn set_filters(&self, filters: &[FileFilter]) -> Result<(), HRESULT> {
            if let Some(ext) = filters.first().and_then(|f| f.extensions.first()) {
                let wide = to_wide(OsStr::new(ext.trim_start_matches('.')));
                // SAFETY: `wide` is null-terminated for the duration of SetDefaultExtension.
                check(unsafe {
                    (self.vtbl().set_default_extension)(self.0.cast(), wide.as_ptr())
                })?;
            }
            let mut wide_pairs: Vec<(Vec<u16>, Vec<u16>)> = filters
                .iter()
                .filter(|filter| !filter.extensions.is_empty())
                .map(|filter| {
                    (
                        to_wide(OsStr::new(&filter.name)),
                        to_wide(OsStr::new(&filter_pattern(&filter.extensions))),
                    )
                })
                .collect();
            if wide_pairs.is_empty() {
                wide_pairs.push((to_wide(OsStr::new("All Files")), to_wide(OsStr::new("*.*"))));
            }
            let specs: Vec<COMDLG_FILTERSPEC> = wide_pairs
                .iter()
                .map(|(name, spec)| COMDLG_FILTERSPEC {
                    pszName: name.as_ptr(),
                    pszSpec: spec.as_ptr(),
                })
                .collect();
            // SAFETY: `wide_pairs` outlives `specs` and the SetFileTypes call.
            check(unsafe {
                (self.vtbl().set_file_types)(self.0.cast(), specs.len() as u32, specs.as_ptr())
            })
        }

        fn show(&self, owner: HWND) -> Result<(), HRESULT> {
            // SAFETY: `self.0` is live; `owner` is either null or the parent window HWND.
            check(unsafe { (self.vtbl().base.show)(self.0.cast(), owner) })
        }

        fn result_path(&self) -> Result<PathBuf, HRESULT> {
            let mut item = MaybeUninit::<ShellItem>::uninit();
            // SAFETY: `self.0` is live and `item` receives an owning IShellItem pointer on success.
            check(unsafe { (self.vtbl().get_result)(self.0.cast(), item.as_mut_ptr()) })?;
            // SAFETY: GetResult succeeded and initialized `item`.
            let item = unsafe { item.assume_init() };
            item.filesystem_path()
        }
    }

    impl Drop for FileDialogCom {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: Releases the owned IFileDialog reference before CoUninitialize.
                unsafe {
                    (self.vtbl().base.base.release)(self.0.cast());
                }
            }
        }
    }

    pub(super) fn run_dialog(owner: usize, request: &DialogRequest) -> Option<PathBuf> {
        let _com = ComGuard::enter().ok()?;
        let is_save = matches!(request, DialogRequest::SaveFile { .. });
        let dialog = FileDialogCom::create(is_save).ok()?;
        dialog.apply_options(request).ok()?;
        match request {
            DialogRequest::PickFolder { title, directory } => {
                dialog.set_title(title).ok()?;
                if let Some(dir) = directory {
                    dialog.set_folder(dir).ok()?;
                }
            }
            DialogRequest::PickFile {
                title,
                directory,
                filters,
            } => {
                dialog.set_filters(filters).ok()?;
                dialog.set_title(title).ok()?;
                if let Some(dir) = directory {
                    dialog.set_folder(dir).ok()?;
                }
            }
            DialogRequest::SaveFile {
                title,
                directory,
                file_name,
                filters,
            } => {
                dialog.set_filters(filters).ok()?;
                dialog.set_title(title).ok()?;
                if let Some(dir) = directory {
                    dialog.set_folder(dir).ok()?;
                }
                if let Some(name) = file_name {
                    dialog.set_file_name(name).ok()?;
                }
            }
        }
        dialog.show(owner as HWND).ok()?;
        dialog.result_path().ok()
    }
}
