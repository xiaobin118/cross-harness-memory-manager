# 系统凭据与异常恢复验收

## 常规测试

```sh
cargo +stable test --locked --test recovery --test recovery_cli
```

这两组测试只使用临时目录和合成数据。新增的故障场景可按函数名单独运行。

| 测试 | 故障注入 | 验收条件 |
| --- | --- | --- |
| `killed_watch_retains_the_original_event_until_its_snapshot_returns` | 中央库不可用，等待真实 `chm memory watch` 报告投递失败后强制终止该子进程。暂时移走快照目录并编辑来源。 | `recover` 返回 `snapshot-missing`，原事件仍待投递。还原目录后，先提交原事件，再处理新内容，重试投递数为 0。 |
| `corrupted_sealed_snapshot_blocks_later_versions_until_restored` | 两个敏感版本已排队，截断第一个快照。 | 连续两次恢复均返回认证失败，两个版本都留在队列中。还原原始密文后按顺序提交，重试投递数为 0，正文未进入检索结果。 |

测试由夹具还原丢失或损坏的快照。未验证操作系统掉电、物理介质损坏或从丢失的密钥中恢复正文。

## 显式测试系统凭据库

Windows x64 的凭据管理器和 Ubuntu 24.04.2（WSL2）上的 GNOME Keyring 46.1 均已通过。Linux 使用全新的临时 HOME、XDG 目录和 `dbus-run-session`。在该会话里用随机临时口令从标准输入解锁 `gnome-keyring-daemon --unlock --components=secrets`，再执行 `gnome-keyring-daemon --start --components=secrets`。确认 Secret Service 的默认集合已就绪后执行下列测试。每次使用新目录，避免用新口令尝试打开上一次的集合。

`tests/system_keys.rs` 默认标记为 ignored。常规测试全部通过时，也要单独确认下列命令实际运行了 1 项测试。

```sh
cargo +stable test --locked --test system_keys -- --ignored --exact system_vault_round_trip_and_removal --nocapture
```

- Windows 使用当前测试用户的凭据管理器。在独立测试账号或临时虚拟机内运行，可隔离系统凭据。仅变更 HOME 无法隔离 Windows 凭据管理器。
- Linux 需要可访问且已解锁的 Secret Service 默认集合。请在独立测试用户或临时 HOME、XDG 目录与私有 D-Bus 会话中启动该服务，再在同一会话运行测试。缺少后端时保留失败结果，不能用模拟提供器代替这项验证。

测试调用 `SystemKeys::provision` 生成随机标识和 32 字节随机密钥，写入服务 `cross-harness-memory-manager.vault`。标识只来自本次创建结果，不接受外部传入的凭据名称。临时状态目录保存标识，测试通过独立 CLI 进程扫描合成 Codex 文件并恢复，校验密封快照可读且不可索引。

随后只删除本次创建的条目，修改合成文件并重新运行恢复。预期返回 `key-unavailable`，原有版本和标识保持不变，系统凭据库再次查询返回 `NoEntry`。清理守卫在断言失败且发生栈展开时尝试删除新建条目。强制终止测试本身、系统崩溃或后端突然离线均可能阻止清理。常规测试的强制终止只作用于未使用系统凭据的监听子进程。
