//! 单核、内核不可抢占：检查条件、入队、阻塞之间不能让出 CPU。
use super::UPSafeCell;
use crate::task::{block_current_and_run_next, current_task, wakeup_task, TaskControlBlock};
use alloc::collections::VecDeque;
use alloc::sync::Arc;

pub struct WaitQueue {
    tasks: UPSafeCell<VecDeque<Arc<TaskControlBlock>>>,
}

impl WaitQueue {
    pub const fn new() -> Self {
        Self {
            // SAFETY: 单核，所有访问发生在 SIE=0 的内核中。
            tasks: unsafe { UPSafeCell::new(VecDeque::new()) },
        }
    }

    pub fn wait(&self, reason: &str) {
        self.tasks
            .exclusive_access()
            .push_back(current_task().expect("没有当前进程"));
        block_current_and_run_next(reason);
    }

    pub fn notify_one(&self) -> bool {
        let task = {
            let mut tasks = self.tasks.exclusive_access();
            let task = tasks.pop_front();
            if tasks.is_empty() {
                tasks.shrink_to_fit();
            }
            task
        };
        if let Some(task) = task {
            wakeup_task(task);
            true
        } else {
            false
        }
    }

    pub fn notify_all(&self) -> usize {
        let mut count = 0;
        while self.notify_one() {
            count += 1;
        }
        count
    }
}
