# MinchOS

一个用 Rust 编写、在 QEMU `virt` 上运行的 RISC-V 64 位教学操作系统。16 章实验从裸机启动开始，逐步实现抢占式调度、SV39 地址空间隔离、进程管理、交互式 Shell、管道和持久化文件系统。

**[运行最终版：campus/ch16](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch16)** · [16 章实验复盘](docs/experiments.md) · [调度与内存追踪实验](https://github.com/LeonniMInCc/MinchOS_origin/blob/campus/ch15/docs/ch15.md)

`main` 保存项目导航和早期实现。要运行完整系统，请直接克隆 `campus/ch16`。各章分别保存在 `campus/ch01` 至 `campus/ch16`，可独立查看源码。

## 在 QEMU 中启动

准备 Git、Make、Python 3.11+、Rust stable（通过 rustup 安装）和提供 `qemu-system-riscv64` 的 QEMU。在一个新目录中执行：

```sh
git clone --branch campus/ch16 https://github.com/LeonniMInCc/MinchOS_origin.git minchos-lab
cd minchos-lab
rustup target add riscv64gc-unknown-none-elf
rustup component add rust-src llvm-tools
make build
make run
```

看到 `ccnuos>` 后，输入 `help` 查看命令，或运行 `12words | 13upper | 14wc`，观察三个进程如何通过管道传递数据。输入 `exit` 正常关机。

## 用两次启动验证持久化

1. 在 `ccnuos>` 输入 `17write`，记下它写入 `readme.txt` 的时间戳，然后输入 `exit`。
2. 在宿主机的同一目录再次执行 `make run`，保留原来的 `fs.img`。
3. 输入 `16cat`，核对 `written at` 后的数字是否与第一次一致。最后用 `exit` 关机。

第一次启动时，读取可能直接命中内存缓存。第二次启动会建立新的缓存，因此读回相同的时间戳可以验证正常关机时的写回。这个实验不覆盖突然断电。

## 按章节阅读源码

| 阶段 | 实验分支 |
| --- | --- |
| 启动与调度 | [ch01 裸机启动](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch01) · [ch02 堆分配](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch02) · [ch03 特权级切换](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch03) · [ch04 协作调度](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch04) · [ch05 抢占调度](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch05) |
| 地址空间与进程 | [ch06 页表与页帧](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch06) · [ch07 虚拟内存](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch07) · [ch08 地址隔离](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch08) · [ch09 进程管理](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch09) |
| 交互与存储 | [ch10 交互 Shell](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch10) · [ch11 管道](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch11) · [ch12 块设备](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch12) · [ch13 文件系统](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch13) |
| 同步、观测与交付 | [ch14 阻塞与同步](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch14) · [ch15 追踪可视化](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch15) · [ch16 回归与持久化](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch16) |

[实验复盘](docs/experiments.md) 记录了每章的实现、验证方法和固定提交。第 15 章的 [离线追踪报告](https://github.com/LeonniMInCc/MinchOS_origin/blob/campus/ch15/docs/trace.html) 可下载后用浏览器打开，查看进程调度、阻塞原因、页帧变化和系统调用耗时。

## 验证状态

16 个章节分支均已归档。第 16 章修复版在本地原始判题器上通过了跨重启持久化检查（30/30）。第 12 章本地为 25/25，最近记录的学校评测为 15/25，仍需核实 `virtio-blk` 就绪检查。各章线上成绩以学校平台为准。

## 早期开发记录

- [第 1 章复盘与启动代码说明](docs/CH01-复盘与代码说明.md) · [早期 Rust 内核](minchos_kernel/)
- [Go 进程与队列模拟](main.go) · [校园项目归档说明](docs/校园项目同步.md)
