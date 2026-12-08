//! Process ownership is acyclic: strong children, weak parent.
use super::{
    context::TaskContext,
    pid::{KernelStack, PidHandle},
};
use crate::{
    mm::memory_set::{self, MemorySet},
    sync::UPSafeCell,
    trap::TrapContext,
};
use alloc::{
    sync::{Arc, Weak},
    vec::Vec,
};
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TaskStatus {
    Ready,
    Running,
    Zombie,
}
pub struct TaskControlBlock {
    pub pid: PidHandle,
    pub kernel_stack: KernelStack,
    pub inner: UPSafeCell<Inner>,
}
pub struct Inner {
    pub status: TaskStatus,
    pub context: TaskContext,
    pub memory: Option<MemorySet>,
    pub parent: Option<Weak<TaskControlBlock>>,
    pub children: Vec<Arc<TaskControlBlock>>,
    pub exit_code: i32,
    pub fd_table: Vec<Option<Arc<dyn crate::fs::File>>>,
}
impl TaskControlBlock {
    pub fn new(elf: &[u8]) -> Arc<Self> {
        let pid = PidHandle::alloc();
        let kernel_stack = KernelStack::new(&pid);
        let (mut memory, entry) = MemorySet::from_elf(elf, pid.0).unwrap();
        memory.protection_test(pid.0);
        memory.with_trap(|cx| {
            *cx = TrapContext::app_init_context(
                entry,
                crate::config::user_stack_range(pid.0).1,
                memory_set::kernel_token(),
                kernel_stack.top,
                crate::trap::trap_handler as *const () as usize,
            )
        });
        let context = TaskContext::goto_trap_return(kernel_stack.top);
        Arc::new(Self {
            pid,
            kernel_stack,
            inner: unsafe {
                UPSafeCell::new(Inner {
                    status: TaskStatus::Ready,
                    context,
                    memory: Some(memory),
                    fd_table: crate::fs::standard_files(),
                    parent: None,
                    children: Vec::new(),
                    exit_code: 0,
                })
            },
        })
    }
    pub fn fork(self: &Arc<Self>) -> Result<Arc<Self>, &'static str> {
        let pid = PidHandle::alloc();
        let mut parent = self.inner.exclusive_access();
        let mut memory = parent.memory.as_ref().unwrap().deep_copy(pid.0)?;
        let kernel_stack = KernelStack::new(&pid);
        let kernel_sp = kernel_stack.top;
        memory.with_trap(|cx| {
            cx.kernel_sp = kernel_sp;
            cx.x[10] = 0;
        });
        let child = Arc::new(Self {
            pid,
            kernel_stack,
            inner: unsafe {
                UPSafeCell::new(Inner {
                    status: TaskStatus::Ready,
                    context: TaskContext::goto_trap_return(kernel_sp),
                    memory: Some(memory),
                    fd_table: parent.fd_table.clone(),
                    parent: Some(Arc::downgrade(self)),
                    children: Vec::new(),
                    exit_code: 0,
                })
            },
        });
        {
            let inner = child.inner.exclusive_access();
            assert_eq!(inner.fd_table.len(), parent.fd_table.len());
            for (a, b) in parent.fd_table.iter().zip(&inner.fd_table) {
                match (a, b) {
                    (Some(a), Some(b)) => assert!(Arc::ptr_eq(a, b)),
                    (None, None) => {}
                    _ => panic!("fork fd table mismatch"),
                }
            }
        }
        parent.children.push(Arc::clone(&child));
        Ok(child)
    }
    pub fn exec(&self, elf: &[u8]) -> Result<(), &'static str> {
        // Validate and construct completely before acquiring/mutating old state.
        let (mut memory, entry) = MemorySet::from_elf(elf, self.pid.0)?;
        memory.with_trap(|cx| {
            *cx = TrapContext::app_init_context(
                entry,
                crate::config::user_stack_range(self.pid.0).1,
                memory_set::kernel_token(),
                self.kernel_stack.top,
                crate::trap::trap_handler as *const () as usize,
            )
        });
        self.inner.exclusive_access().memory = Some(memory);
        Ok(())
    }
}
