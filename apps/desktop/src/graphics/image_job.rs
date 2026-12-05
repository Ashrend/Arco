use std::{
    io,
    sync::{Arc, mpsc},
    thread,
};

use winit::window::Window;

pub(crate) struct ImageJob<T>(mpsc::Receiver<io::Result<T>>);

impl<T: Send + 'static> ImageJob<T> {
    pub(super) fn spawn(
        window: &Arc<Window>,
        load: impl FnOnce() -> io::Result<T> + Send + 'static,
    ) -> io::Result<Self> {
        let window = Arc::downgrade(window);
        let (send, receive) = mpsc::channel();
        thread::Builder::new().spawn(move || {
            if send.send(load()).is_ok()
                && let Some(window) = window.upgrade()
            {
                window.request_redraw();
            }
        })?;
        Ok(Self(receive))
    }

    pub(crate) fn poll(&self) -> Option<io::Result<T>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err(io::Error::other("图像加载线程已退出")))
            }
        }
    }
}
