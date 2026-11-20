# ch07 作业修正版（尚未提交）

## 修改依据与边界

用户给出的线上结果是构建成功、20/35、一个判据失败；本次修复针对 SUM 关闭的 15 分要求，并落实作业截图要求的地址空间抽象和 ELF 权限。没有修改版本号、Cargo 配置、链接布局、原有用户程序、评分器或 checkpoints，没有引入 ch08 独立地址空间/跳板，没有 commit/push。

旧教程版本保存在本地 `archive/ch07-shared-sum`（c498597），旧日志 `docs/ch07-logs/` 保留。`docs/ch07.md` 标为历史教程；当前结果单独写入 `docs/ch07-assignment-logs/`。

## 必要修复

- `os/src/mm/memory_set.rs`：内核依链接符号保持 RX/R/RW、U=0；用户槽位不再整体 RWXU 恒等映射。用户 ELF 和栈用页帧池分配的 Framed 页，池本身是 supervisor-only RW 恒等映射。`enable_paging` 写入 satp、sfence.vma，并真实读回 satp 和 sstatus，确认 SUM=0。
- `os/src/loader.rs`：通过 `MemorySet::from_elf` 准备全部应用，再安装到共享页表；不再直接写 U 地址或清空未映射的槽位。栈由 Framed 分配器清零。
- `os/src/syscall/fs.rs`：写系统调用检查任务所有权、U/R 页权限、溢出及跨页，通过 S-only 物理别名复制，再输出。没有临时开启 SUM。
- `os/src/trap/mod.rs`：每次进入 Rust trap handler 断言真实 SUM=0；用户不可执行页触发 InstructionPageFault 时终止该任务，不让整个内核 panic。

## 截图任务对应实现

- `VPNRange`：受检的连续 VPN 范围及遍历。
- `MapArea`：Identical/Framed 类型、范围、权限、任务所有者、独占 `FrameTracker`；非页对齐起点跨页复制，剩余内存清零。
- `MemorySet::push` / `insert_framed_area`：拒绝重叠，分配/映射失败回滚叶映射，释放临时帧和空页表。
- `MemorySet::from_elf`：复用现有 `ElfFile`，校验每个 PT_LOAD 的边界、文件内容与入口，按 ELF R/W/X 建立 USER 映射，拒绝 W+X、无 R 和未知权限。相邻段若共享一个 VPN，明确拒绝而不静默合并成 RWX。启动逐字节核对装入数据/BSS，逐页核对权限。
- `init_kernel_space` / `enable_paging`：内核六个 supervisor 区域；用户区留空待装载。原内核栈、trap 路径和共享 satp 保持，不承诺用户任务间硬件隔离。
- `os/src/mm/page_table.rs`：回收空目录和压缩元数据，供失败回滚/用户退出使用。
- `os/src/task/mod.rs`：任务退出解除本任务映射并回收帧。
- `os/src/mm/mod.rs`：保持原有帧/堆核对；启动和关机压缩永久元数据，确保比较同一基线。关机保留的内核页表计入 live_kernel_tables，不虚称全部物理页已释放。

## 真实验证

环境（先设置）：

```sh
export RUSTUP_HOME=/home/dynamit/.local/share/minchos-tools/rustup
export CARGO_HOME=/home/dynamit/.local/share/minchos-tools/cargo
export PATH=/home/dynamit/.local/share/minchos-tools/bin:/home/dynamit/.local/share/minchos-tools/cargo/bin:$PATH
```

在本仓库根目录执行：

```sh
python3 tools/verify-ch07.py
python3 tools/grade-ch07.py
python3 tools/verify-ch07.py --mode debug
python3 tools/grade-ch07.py --mode debug
python3 tools/test-ch07.py --cache
python3 tools/test-ch07-protection.py
python3 tools/exercise-ch07.py
```

结果：

- 原代码先运行新验收失败于 SUM=0，保留 `red-test.log` / `red-qemu.log`。
- release/debug 构建零 warning；QEMU 全部原用户任务完成，内核写保护、syscall 越界/溢出拒绝、帧/堆核对通过；启动/每次 trap/读取用户内存均实际断言 SUM=0。
- **release 与 debug 原版同-ref 判题均 35/35**。原有两个 10 分项和缺失的 15 分项均通过；评分器是从同一个 `origin/main` 提取的未改动 `tools/grade.py`、`tools/checker.py`、`docs/checkpoints.toml`。`*-grader-provenance.json` 记录 ref、文件哈希、镜像哈希与命令，`*-grade.json` 记录逐项成绩。这是本地复现，不代表已经重新提交线上。
- 内核自检：非对齐起点跨页复制、零填充、错误权限/溢出/跨任务拒绝、重叠拒绝、部分 append 成功后冲突的回滚、Drop 帧数恢复。并非只输出成功标记。
- host ELF tests 在 debug/release 都通过；缓存测试检查改用户源后拒绝旧内核构建、重建嵌入新 ELF、改排序后的入口正确。
- `test-ch07-protection.py` 只在 scratch 新增两个攻击程序；release/debug 均观测写用户代码 StorePageFault、执行栈数据 InstructionPageFault，原写内核测试仍触发 StorePageFault。内核继续执行至干净关机，原用户源码不变。
- 六个 scratch 实验通过：内核 text RWX/RX 对照、启动栈漏映射首个 GDB 故障、无 sfence 的实际 QEMU 行为、SUM=0 正常运行、恶意最后一个 ELF 事前拒绝。no-sfence 在此 QEMU 上仍成功不证明该指令可以省略；生产代码保留屏障。

测试脚本中只更新了本地验收的逻辑段数（原 8 → 内核 6，用户动态映射）和 SUM-off 实验预期；没有改动任何上游评分规则。新测试与日志用于证明真实行为，不是为评分伪造输出。
