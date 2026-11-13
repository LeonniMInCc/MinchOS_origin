/* 用户程序链接脚本
 *
 * 静态脚本：tools/build-user.py 用 --defsym=APP_BASE 设置基址。
 * 每个程序占独立的 128 KiB 物理槽，内核一次性装载全部程序。
 *
 * 第 7 周引入分页后，这个地址会变成"虚拟地址"，
 * 每个程序都可以以为自己独占它。
 */

OUTPUT_ARCH(riscv)
ENTRY(_start)

BASE_ADDRESS = DEFINED(APP_BASE) ? APP_BASE : 0x80800000;

SECTIONS
{
    . = BASE_ADDRESS;

    .text : {
        /* 入口必须是程序的第一条指令：内核直接跳到 BASE_ADDRESS */
        *(.text.entry)
        *(.text .text.*)
    }

    . = ALIGN(4K);
    .rodata : {
        *(.rodata .rodata.*)
        *(.srodata .srodata.*)
    }

    . = ALIGN(4K);
    .data : {
        *(.data .data.*)
        *(.sdata .sdata.*)
    }

    .bss : {
        start_bss = .;
        *(.bss .bss.*)
        *(.sbss .sbss.*)
        end_bss = .;
    }

    ASSERT(end_bss <= BASE_ADDRESS + 0x20000, "app exceeds slot")

    /* 用户程序不需要自带栈 —— 内核会在 sp 里放好 USER_STACK 的栈顶 */

    /DISCARD/ : {
        *(.eh_frame)
        *(.debug*)
    }
}
