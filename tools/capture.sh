#!/usr/bin/env bash
# 用法：CCNUOS_INPUT=tools/demo-input.txt tools/capture.sh LOG QEMU [ARGS...]
# 等待提示符后一次性发送输入；不再按字节/行添加延时，保留超时/退出状态。
set -eu
exec python3 "$(dirname "$0")/capture.py" "$@"
