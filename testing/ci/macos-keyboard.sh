#!/usr/bin/env bash
# 只在 GitHub 托管的临时 macOS 机器上为 WebKit 启用 Tab 遍历按钮。
set -euo pipefail

if [[ $(uname -s) != Darwin || ${GITHUB_ACTIONS:-} != true || ${AURIGA_RUNNER_ENVIRONMENT:-} != github-hosted || $# == 0 ]]; then
  echo "需要 GitHub 托管的 macOS 环境和测试命令" >&2
  exit 1
fi

key=AppleKeyboardUIMode
read_mode() {
  local value
  if value=$(defaults read -g "$key" 2>&1); then
    [[ $value =~ ^-?[0-9]+$ && $(defaults read-type -g "$key") == "Type is integer" ]] || return 1
    echo "$value"
  elif [[ $value == *"does not exist"* ]]; then
    echo absent
  else
    echo "无法读取 $key" >&2
    return 1
  fi
}

restore() {
  local status=$?
  if [[ $original == absent ]]; then
    defaults delete -g "$key"
  else
    defaults write -g "$key" -int "$original"
  fi
  [[ $(read_mode) == "$original" ]] || { echo "$key 恢复校验失败" >&2; exit 1; }
  exit "$status"
}

original=$(read_mode)
trap restore EXIT
defaults write -g "$key" -int 3
[[ $(read_mode) == 3 ]] || { echo "$key 设置校验失败" >&2; exit 1; }
"$@"
