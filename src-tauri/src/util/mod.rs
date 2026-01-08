use serde::{Serialize, Serializer};
use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use tauri::{AppHandle, Manager};
use tokio::sync::oneshot;

/// 在主线程上执行一个 Future，并在当前线程（通常是 Tokio worker）等待结果。
///
/// 这个函数会将 Future 转移到主线程，利用主线程的消息循环进行驱动（Poll）。
/// 当前线程会挂起（await），直到主线程的任务完成并通过 Channel 返回结果。
pub async fn run_on_tauri_main<F, T>(app: AppHandle, fut: F) -> T
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    // 1. 创建一个通信通道，用于从主线程传回结果
    let (tx, rx) = oneshot::channel();

    // 2. 将 Future 和 Sender 包装到共享状态中
    // 我们需要 Pin<Box<...>> 因为 Future 必须在内存中固定
    let state = Arc::new(TaskState {
        app: app.clone(),
        future: Mutex::new(Some(Box::pin(fut))),
        sender: Mutex::new(Some(tx)),
    });

    // 3. 触发第一次 Poll（将其投递到主线程）
    let state_clone = state.clone();
    let _ = app.run_on_main_thread(move || {
        poll_on_main_thread(state_clone);
    });

    // 4. 在当前线程（Worker 线程）等待结果
    // 如果 rx 报错，说明主线程可能在任务完成前崩溃或应用退出了
    rx.await
        .expect("Failed to receive result from main thread task")
}

// --- 内部辅助结构和逻辑 ---

struct TaskState<F, T> {
    app: AppHandle,
    // 存放正在运行的 Future
    future: Mutex<Option<Pin<Box<F>>>>,
    // 存放结果发送端，一旦完成就发送并置空
    sender: Mutex<Option<oneshot::Sender<T>>>,
}

// 实现 Wake trait，这样 Future 里的 Waker 就能知道如何“唤醒”任务
// 这里的“唤醒”实际上是：再次向主线程投递一个 Poll 请求
impl<F, T> Wake for TaskState<F, T>
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    fn wake(self: Arc<Self>) {
        self.wake_by_ref()
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let state = self.clone();
        // 关键点：当 Future 准备好继续运行时，不要直接 Poll，
        // 而是通过 run_on_main_thread 把 Poll 操作排队到主线程的消息循环中。
        let _ = self.app.run_on_main_thread(move || {
            poll_on_main_thread(state);
        });
    }
}

// 实际的轮询逻辑，这段代码永远只会在 Main Thread 运行
fn poll_on_main_thread<F, T>(state: Arc<TaskState<F, T>>)
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let mut future_slot = state.future.lock().unwrap();

    // 如果 Future 还在（没完成），我们就 Poll 它
    if let Some(future) = future_slot.as_mut() {
        // 从 Arc<TaskState> 创建标准 Waker
        let waker = Waker::from(state.clone());
        let mut cx = Context::from_waker(&waker);

        match future.as_mut().poll(&mut cx) {
            Poll::Ready(result) => {
                // 任务完成！发送结果
                if let Some(tx) = state.sender.lock().unwrap().take() {
                    let _ = tx.send(result);
                }
                // 释放 Future
                *future_slot = None;
            }
            Poll::Pending => {
                // 任务还没好。
                // 什么都不做，直接函数返回。
                // 这样主线程就可以继续处理下一个 Windows 消息（保持 UI 响应）。
                // 等到底层任务 ready 了，它会调用 wake()，从而再次触发这个函数。
            }
        }
    }
}

/// A serializer wrapper around an iterator.
pub struct SerIter<I>(RefCell<I>);

impl<I> SerIter<I> {
    pub fn new(iter: I) -> Self {
        Self(RefCell::new(iter))
    }
}

impl<I, T> Serialize for SerIter<I>
where
    I: Iterator<Item = T>,
    T: Serialize,
{
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.collect_seq(self.0.borrow_mut().by_ref())
    }
}
