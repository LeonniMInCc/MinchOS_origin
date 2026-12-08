//! Ordinary unprivileged no-heap process; no filesystem and no kernel shell.
#![no_std]
#![no_main]
#[macro_use]
extern crate user_lib;
use user_lib::{exec, fork, read, sys_write, waitpid};

// Fixed no-heap limit. Fork every stage before waiting: producers can fill the
// 32-byte ring before consumers have even entered exec.
fn run_pipeline(line: &str, background: bool) {
    use user_lib::{close, dup2, pipe};
    const MAX: usize = 8;
    let mut stages = [""; MAX];
    let mut n = 0;
    for stage in line.split('|') {
        if n == MAX || stage.trim().is_empty() || stage.contains('>') {
            println!("ccnuos: invalid pipeline (1..8 nonempty stages; no filesystem)");
            return;
        }
        stages[n] = stage.trim();
        n += 1;
    }
    let mut pipes = [[-1i32; 2]; MAX - 1];
    let mut made = 0;
    for pair in pipes.iter_mut().take(n - 1) {
        if pipe(pair) < 0 {
            break;
        }
        made += 1;
    }
    let close_all = || {
        for pair in pipes.iter().take(made) {
            close(pair[0] as usize);
            close(pair[1] as usize);
        }
    };
    if made != n - 1 {
        close_all();
        println!("ccnuos: pipe failed");
        return;
    }
    let mut pids = [-1isize; MAX];
    let mut started = 0;
    for i in 0..n {
        let pid = fork();
        if pid < 0 {
            println!("ccnuos: fork failed");
            break;
        }
        if pid == 0 {
            let ok = (i == 0 || dup2(pipes[i - 1][0] as usize, 0) == 0)
                && (i + 1 == n || dup2(pipes[i][1] as usize, 1) == 1);
            close_all(); // CHILD ORIGINALS: duplicated stdio is the only survivor.
            if !ok {
                user_lib::sys_exit(126);
            }
            exec(stages[i]);
            // stdout may be a pipe whose reader failed: diagnostics use stderr.
            user_lib::sys_write(2, b"ccnuos: pipeline exec failed\n");
            user_lib::sys_exit(127);
        }
        pids[started] = pid;
        started += 1;
    }
    close_all(); // PARENT ORIGINALS: release before any wait, including rollback.
    for &pid in pids.iter().take(started) {
        if background && started == n {
            println!("background pid={}", pid);
        } else {
            let mut code = 0;
            waitpid(pid, &mut code);
            println!("[{}] 退出码 {}", pid, code);
        }
    }
}

#[no_mangle]
pub fn main() -> i32 {
    println!("CCNUOS shell —— help 查看程序，exit 退出");
    let mut line = [0u8; 256];
    let mut len = 0;
    let mut overflow = false;
    let mut cr = false;
    let mut history = [[0u8; 256]; 8];
    let mut lengths = [0usize; 8];
    let mut count = 0usize;
    let mut cursor = 0usize;
    let mut draft = [0u8; 256];
    let mut draft_len = 0;
    let mut escape = 0;
    print!("ccnuos> ");
    loop {
        let mut byte = [0];
        if read(0, &mut byte) != 1 {
            return -1;
        }
        // WNOHANG: never block the editor waiting for a live background child.
        loop {
            let mut code = 0;
            let pid = user_lib::syscall::sys_waitpid(-1, &mut code as *mut i32 as usize, 1);
            if pid <= 0 {
                break;
            }
            println!("background reaped pid={} code={}", pid, code);
        }
        let c = byte[0];
        if c == b'\n' && cr {
            cr = false;
            continue;
        }
        cr = c == b'\r';
        if escape != 0 {
            if escape == 1 && c == b'[' {
                escape = 2;
                continue;
            }
            if escape == 2 && (c == b'A' || c == b'B') {
                if cursor == count {
                    draft = line;
                    draft_len = len;
                }
                if c == b'A' {
                    cursor = cursor.saturating_sub(1);
                } else {
                    cursor = (cursor + 1).min(count);
                }
                for _ in 0..len {
                    sys_write(1, b"\x08 \x08");
                }
                if cursor == count {
                    line = draft;
                    len = draft_len;
                } else {
                    line = history[cursor];
                    len = lengths[cursor];
                }
                sys_write(1, &line[..len]);
                overflow = false;
            }
            escape = 0;
            continue;
        }
        if c == 27 {
            escape = 1;
            continue;
        }
        match c {
            b'\r' | b'\n' => {
                println!();
                if overflow {
                    println!("ccnuos: command too long (256 bytes maximum)");
                } else {
                    let name = core::str::from_utf8(&line[..len]).unwrap_or("").trim();
                    if !name.is_empty() {
                        if count == 8 {
                            history.copy_within(1..8, 0);
                            lengths.copy_within(1..8, 0);
                            count -= 1;
                        }
                        history[count] = line;
                        lengths[count] = len;
                        count += 1;
                    }
                    match name {
                        "" => {},
                        "help" => println!("00hello_world 01yield_a 02yield_b 03yield_c 04spin_x 05spin_y 06timer 07bad_syscall_arg 08bad_instruction 09bad_address 10bad_kernel_write 11forktest fdcheck help exit"),
                        "exit" => {
                            let mut code = 0;
                            loop {
                                let pid = waitpid(-1,&mut code);
                                if pid < 0 { break; }
                                println!("shutdown reaped pid={} code={}",pid,code);
                            }
                            println!("再见。"); return 0;
                        },
                        _ => {
                            let background = name.ends_with('&');
                            let name = if background { name[..name.len()-1].trim() } else { name };
                            let (name, redirect) = if let Some((cmd, target)) = name.split_once('>') {
                                if target.trim() != "stdout" || cmd.trim().is_empty() {
                                    println!("ccnuos: unsupported redirect (only stdout; no filesystem)");
                                    len = 0; overflow = false; cursor = count;
                                    print!("ccnuos> "); continue;
                                }
                                (cmd.trim(), true)
                            } else { (name, false) };
                            if name.contains('|') {
                                run_pipeline(name, background);
                                len = 0; overflow = false; cursor = count;
                                print!("ccnuos> "); continue;
                            }
                            let pid = fork();
                            if pid == 0 {
                                if redirect {
                                    use user_lib::syscall::{sys_dup,sys_close};
                                    let saved = sys_dup(1);
                                    if saved < 0 { return 126; }
                                    assert_eq!(sys_close(1),0);
                                    assert_eq!(sys_dup(saved as usize),1);
                                    assert_eq!(sys_close(saved as usize),0);
                                }
                                exec(name);
                                println!("ccnuos: 找不到命令 \"{}\"", name);
                                return 127;
                            }
                            if pid < 0 { println!("ccnuos: fork failed"); }
                            else if background { println!("background pid={}",pid); }
                            else {
                                let mut code = 0;
                                waitpid(pid, &mut code);
                                println!("[{}] 退出码 {}", pid, code);
                            }
                        }
                    }
                }
                len = 0;
                overflow = false;
                cursor = count;
                draft_len = 0;
                print!("ccnuos> ");
            }
            8 | 127 => {
                if len > 0 && !overflow {
                    len -= 1;
                    sys_write(1, b"\x08 \x08");
                }
            }
            32..=126 => {
                if len < line.len() && !overflow {
                    line[len] = c;
                    len += 1;
                    sys_write(1, &byte);
                } else {
                    overflow = true;
                }
            }
            _ => {}
        }
    }
}
