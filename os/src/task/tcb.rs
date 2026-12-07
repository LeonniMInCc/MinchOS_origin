//! Owned task resources. Never dropped on this task's own kernel stack.
use super::context::TaskContext;
use crate::mm::memory_set::MemorySet;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TaskStatus {
    UnInit,
    Ready,
    Running,
    Exited,
}
pub struct TaskControlBlock {
    pub task_status: TaskStatus,
    pub task_cx: TaskContext,
    pub memory: Option<MemorySet>,
}
impl TaskControlBlock {
    pub const fn uninit() -> Self {
        Self {
            task_status: TaskStatus::UnInit,
            task_cx: TaskContext::zero_init(),
            memory: None,
        }
    }
}
