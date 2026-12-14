#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::sync::{mutex_create, mutex_lock, mutex_unlock};
use user_lib::{close, fork, lseek, open, read, waitpid, write, yield_now, CREATE, RDWR, TRUNC};

#[no_mangle]
pub fn main() -> i32 {
    let id = mutex_create();
    assert!(id >= 0, "mutex_create must return a valid ID");
    let id = id as usize;
    assert_eq!(mutex_lock(usize::MAX), -1);
    assert_eq!(mutex_unlock(usize::MAX), -1);
    assert_eq!(
        mutex_unlock(id),
        -1,
        "unlocked mutex must reject double unlock"
    );
    let fd = open("sync-counter", CREATE | RDWR | TRUNC);
    assert!(fd >= 0);
    let fd = fd as usize;
    assert_eq!(write(fd, &0u32.to_ne_bytes()), 4);
    let mut children = [0; 4];
    for slot in children.iter_mut() {
        let pid = fork();
        assert!(pid >= 0);
        if pid == 0 {
            for _ in 0..20 {
                assert_eq!(mutex_lock(id), 0);
                assert_eq!(lseek(fd, 0, 0), 0);
                let mut bytes = [0; 4];
                assert_eq!(read(fd, &mut bytes), 4);
                yield_now();
                let n = u32::from_ne_bytes(bytes) + 1;
                assert_eq!(lseek(fd, 0, 0), 0);
                assert_eq!(write(fd, &n.to_ne_bytes()), 4);
                assert_eq!(mutex_unlock(id), 0);
                yield_now();
            }
            return 0;
        }
        *slot = pid;
    }
    for pid in children {
        let mut code = -1;
        assert_eq!(waitpid(pid, &mut code), pid);
        assert_eq!(code, 0);
    }
    let mut bytes = [0; 4];
    assert_eq!(lseek(fd, 0, 0), 0);
    assert_eq!(read(fd, &mut bytes), 4);
    assert_eq!(
        u32::from_ne_bytes(bytes),
        80,
        "lost critical-section update"
    );
    assert_eq!(close(fd), 0);
    println!("[synccheck] PASS: 4 workers, 80 serialized updates");
    0
}
