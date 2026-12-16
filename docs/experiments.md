# MinchOS 实验复盘：从启动到跨重启读回文件

项目运行在 QEMU virt 的 RISC-V 64 位环境中。每章是独立分支，按章节顺序学习即可；相邻分支不一定互为父子。点章节名看最新源码，点提交号看这次归档的固定版本。

## 一条命令怎样走完整个系统

在 Shell 输入 `17write` 时，内核先调度 Shell 创建的子进程，从磁盘读出 ELF，建立独立页表。用户程序通过系统调用打开 `readme.txt`，文件描述符指向打开的文件，inode 将文件偏移映射到块号。写入先更新缓存，关机同步时才需要把仍然脏的块交给 virtio-blk。重启后运行 `16cat`，新的内核只能从磁盘重新取回内容。这解释了为什么同一次启动能读到文件，仍不足以证明持久化。

|章节|实现过程|如何观察|归档版本|
|---|---|---|---|
|[ch01 裸机启动](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch01)|OpenSBI 移交控制权后，汇编设置栈，Rust 入口清零 BSS，再用 SBI 输出段地址。|看见内核入口、栈和各段范围，最后主动关机。|[770094c](https://github.com/LeonniMInCc/MinchOS_origin/commit/770094c0e8fe3f177787a9fa1024209deb02fda2)|
|[ch02 堆分配](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch02)|把内核保留的内存交给伙伴分配器，让动态容器可以申请和释放空间。|反复分配、释放，比较前后占用。|[b61c9ce](https://github.com/LeonniMInCc/MinchOS_origin/commit/b61c9ceba56b258142545889fe351ba42fd22f29)|
|[ch03 特权级切换](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch03)|保存用户现场，经 Trap 处理系统调用，再恢复寄存器返回用户态。|用户程序可以打印；异常只终止当前程序。|[b81b6d2](https://github.com/LeonniMInCc/MinchOS_origin/commit/b81b6d297a5d97cca48902c677b5025960f12114)|
|[ch04 协作调度](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch04)|为每个任务保留上下文，yield 时切换栈和寄存器。|多个任务交错打印，恢复时各自的计数延续。|[7e5611c](https://github.com/LeonniMInCc/MinchOS_origin/commit/7e5611cef9867886043599d836f586cce3eafce7)|
|[ch05 抢占调度](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch05)|设置定时中断，时间片到期把当前任务放回就绪队列。|不主动 yield 的计算任务也能轮流推进。|[18cd385](https://github.com/LeonniMInCc/MinchOS_origin/commit/18cd385c16206aac0b618ef9848b84b0e59c6f91)|
|[ch06 页表与页帧](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch06)|用页帧所有者管理回收，以 SV39 三级页表建立映射。|映射后能翻译回原物理页，解除映射后回收。|[c50cff7](https://github.com/LeonniMInCc/MinchOS_origin/commit/c50cff7cc2ec459c608db0d016576bea6bccab64)|
|[ch07 虚拟内存](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch07)|分段映射内核，开启分页，解析 ELF 并区分读写执行权限。|启用分页后仍能运行用户程序，内核代码页受保护。|[b1f49b8](https://github.com/LeonniMInCc/MinchOS_origin/commit/b1f49b854c4500c3aa4752eb22a5b1d10c69c7ea)|
|[ch08 地址隔离](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch08)|每个进程使用独立页表和内核栈，借助跳板页切换地址空间。|不同进程使用相同的虚拟地址却保存不同数据。|[804dbf0](https://github.com/LeonniMInCc/MinchOS_origin/commit/804dbf085cefdeea8f492c40d05d786962dfa17d)|
|[ch09 进程管理](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch09)|fork 复制上下文，exec 替换程序，waitpid 回收退出进程。|核对父子返回值、退出码和回收后的页帧基线。|[73a5ec9](https://github.com/LeonniMInCc/MinchOS_origin/commit/73a5ec9f67ebea49fdc39e006bf961f1d3cbd502)|
|[ch10 交互 Shell](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch10)|标准流接入文件描述符表；Shell 解析命令并启动子进程。|异常程序退出后运行 18ls；此章列出的是内嵌 ELF。|[2ad1856](https://github.com/LeonniMInCc/MinchOS_origin/commit/2ad1856f29b183b0981e13ce7e176fde0a5d432b)|
|[ch11 管道](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch11)|通过共享环形缓冲区连接读写端，dup 重定向标准流。|运行 `12words \| 13upper \| 14wc`，关闭最后一个写端后读端收到 EOF。|[15907aa](https://github.com/LeonniMInCc/MinchOS_origin/commit/15907aab42541f932040aaf893ec87c3a8976fa3)|
|[ch12 块设备](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch12)|扫描 MMIO 槽位、建立 virtqueue，使用 DMA 传输块，在缓存中合并修改。|验证 v1/v2、重复启动计数和脏块写回。线上就绪检查仍待核实。|[b2b161a](https://github.com/LeonniMInCc/MinchOS_origin/commit/b2b161a7893cd5992862c7c8641690b438a433fd)|
|[ch13 文件系统](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch13)|通过位图、inode 和目录定位文件，制作磁盘镜像并从盘中加载程序。|写 readme.txt 后读取；已有镜像应保留，不能每次启动都格式化。|[924987f](https://github.com/LeonniMInCc/MinchOS_origin/commit/924987f4c4cd947ddad49881507b3a64053c0604)|
|[ch14 阻塞与同步](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch14)|等待队列连接阻塞与唤醒，串口中断接收输入，使用锁、信号量和条件变量。|哲学家和生产者消费者可以继续运行，死锁用例单独报告。|[2e8b6c2](https://github.com/LeonniMInCc/MinchOS_origin/commit/2e8b6c2ce0c99acad0ecce5151b159bb96ee53d3)|
|[ch15 追踪可视化](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch15)|用编译开关采集调度、系统调用和页帧事件，离线渲染时间线。|区分调用总耗时与实际运行区间；对比开关追踪的成本。|[89ad47e](https://github.com/LeonniMInCc/MinchOS_origin/commit/89ad47e5ee09a97a6489e1d3fce4da8e990267ac)|
|[ch16 回归与持久化](https://github.com/LeonniMInCc/MinchOS_origin/tree/campus/ch16)|关机前同步脏块，复用同一镜像，在新 QEMU 进程中读回文件。|第一次运行 17write 后退出，第二次仅运行 16cat，核对上次写入的时间戳。|[9ae61fc](https://github.com/LeonniMInCc/MinchOS_origin/commit/9ae61fc8b75fd7809b0108ddeeb737079baa8ba5)|

## 复现与验收边界

准备 Rust stable、`riscv64gc-unknown-none-elf`、`llvm-tools`、Python 3.11+、Make 和 QEMU RISC-V。建议使用新目录，避免误用其他章节的磁盘。

```sh
git clone --branch campus/ch16 https://github.com/LeonniMInCc/MinchOS_origin.git minchos-lab
cd minchos-lab
make build
make run
```

在第一次 Shell 依次输入 `17write`、`exit`，记下写入时间戳。再次 `make run`，输入 `16cat`、`exit`。两次运行之间不要删除或重建 `fs.img`。这里只验证正常关机，不保证突然断电后的恢复。

- 第 1 章：学校本地跟踪分支仍是起始骨架。GitHub 归档沿用原骨架接口，按 `main/minchos_kernel` 恢复启动步骤，已在 QEMU 核对段地址输出与关机。
- 第 10 章：补齐 18ls 后，故障后的 Shell 恢复用例本地通过。
- 第 12 章：本地判题 25/25；最近收到的学校结果是 15/25，缺少驱动就绪输出。没有对应任务的完整串口记录，线上原因尚未确认。
- 第 13 至 16 章：镜像制作脚本沿用 Make 选定的 Cargo，避免加载个人工具链目录。第 16 章的跨重启检查在起始版本复现 15/30，修复版本本地 30/30。

这些是各阶段的实验记录。GitHub 分支归档不表示所有章节均已通过学校线上评测。
