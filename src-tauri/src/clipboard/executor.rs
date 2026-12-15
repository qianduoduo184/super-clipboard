use tokio::sync::{mpsc, oneshot};

type Job = Box<dyn FnOnce() + Send + 'static>;

/// One bounded worker for clipboard/database commands; waiting never occupies the UI thread.
pub struct ClipboardExecutor {
    sender: mpsc::Sender<Job>,
}

impl ClipboardExecutor {
    pub fn new() -> anyhow::Result<Self> {
        let (sender, mut receiver) = mpsc::channel::<Job>(64);
        std::thread::Builder::new().name("clipboard-commands".into()).spawn(move || {
            while let Some(job) = receiver.blocking_recv() { job(); }
        })?;
        Ok(Self { sender })
    }

    pub async fn execute<T: Send + 'static>(
        &self,
        operation: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let (reply, response) = oneshot::channel();
        self.sender.send(Box::new(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(operation))
                .unwrap_or_else(|_| Err("后台剪贴板操作发生异常，请查看诊断日志".into()));
            let _ = reply.send(result);
        })).await.map_err(|_| "剪贴板工作线程已关闭".to_string())?;
        response.await.map_err(|_| "剪贴板工作线程未返回结果".to_string())?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{mpsc as channel, Arc};
    use std::time::Duration;

    #[test]
    fn operations_use_one_background_thread_and_preserve_errors() {
        let executor = ClipboardExecutor::new().unwrap();
        let caller = std::thread::current().id();
        let first = tauri::async_runtime::block_on(executor.execute(|| Ok(std::thread::current().id()))).unwrap();
        let second = tauri::async_runtime::block_on(executor.execute(|| Ok(std::thread::current().id()))).unwrap();
        assert_ne!(caller, first);
        assert_eq!(first, second);
        assert_eq!(tauri::async_runtime::block_on(executor.execute::<()>(|| Err("original failure".into()))), Err("original failure".into()));
        assert_eq!(tauri::async_runtime::block_on(executor.execute(|| Ok(42))).unwrap(), 42);
    }

    #[test]
    fn queued_operations_cannot_overlap() {
        let executor = Arc::new(ClipboardExecutor::new().unwrap());
        let (entered, started) = channel::channel();
        let (release, wait) = channel::channel();
        let first = executor.clone();
        let worker = std::thread::spawn(move || tauri::async_runtime::block_on(first.execute(move || {
            entered.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(3)).unwrap();
            Ok(())
        })));
        started.recv_timeout(Duration::from_secs(3)).unwrap();
        let (done, completed) = channel::channel();
        let second = executor.clone();
        let next = std::thread::spawn(move || tauri::async_runtime::block_on(second.execute(move || {
            done.send(()).unwrap(); Ok(())
        })));
        assert!(completed.recv_timeout(Duration::from_millis(50)).is_err());
        release.send(()).unwrap();
        completed.recv_timeout(Duration::from_secs(3)).unwrap();
        worker.join().unwrap().unwrap();
        next.join().unwrap().unwrap();
    }
}
