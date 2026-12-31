# 从召回到交付验收

桌面端打开「使用反馈」，刷新后展开「任务反馈」。同一条 DSH 记忆可以被 Codex 或 Claude 使用，来源列始终指向原记忆。任务 ID 关联本次调用的各步，独立于长期会话和记忆版本。

## 启用自动记录

默认关闭。先完成扫描并核对可信状态目录里的 `recall.json` 映射。升级可执行文件和整个 `integrations/recall-clients` 脚本目录。按[客户端配置](recall-clients.md)选择自己的宿主，生成片段时在最后加 `--activity`。命令只打印片段，需合并到原来的用户级配置，避免同时启用两个重复的 Hook。

```powershell
# 在 Windows 便携包解压目录。把目录改为实际的 CHM 状态目录。
$chm = (Resolve-Path .\chm-sidecar.exe).Path
$state = (Resolve-Path 'C:\local\chm-state').Path
node integrations/recall-clients/configure.mjs claude $chm $state --activity
node integrations/recall-clients/configure.mjs codex $chm $state --activity
```

Linux 示例，替换为已安装的绝对路径。

```sh
node integrations/recall-clients/configure.mjs codex /opt/chm/chm /var/lib/chm/demo --layered-codex --activity
```

[DSH 插件](recall-dsh.md)更新 `index.mjs` 后，在原有 `enabled`、`chm`、`state` 同级添加 `"activity": true`。重启对应客户端，在已映射工作区提交任务。若需停用，移除该设置或用原参数重新生成不带 `--activity` 的 Hook 配置。

## 读懂一行任务

| 证据 | 采集位置 | 能说明什么 |
| --- | --- | --- |
| 调用端配置、召回 | 选择启用的 Hook 或 DSH 插件 | 本轮返回给哪个配置的客户端、返回的来源及版本、提示或正文或清单，也记录可归属项目的无匹配 |
| 模型请求 | 能独立观察模型请求的受信宿主 | `observe` 比对消费方和整组元数据，或由评估器报告最终请求内容吻合 |
| 输出与记忆 | 交付物检查器 | 输出是否满足特定历史条件。无检查器、缺少证据、输出无法判定时显示未知 |
| 任务验收 | 当前任务的检查器 | 通过、未达要求、执行失败以及尝试次数。通过率只计已有评估的任务 |

普通 Hook 只能看到自己发出的内容。未接入观察器或验收器时，后续列保持未核实或待评估。CHM 不抓取聊天历史，也不会调用额外模型推测是否采用。输出吻合是可观察的行为证据，不能证明模型的内部推理。当前要求覆盖旧记忆时，输出相悖也可以通过验收。

## 接入受信宿主

使用 [assessment.mjs](../integrations/recall-clients/assessment.mjs) 在宿主代码内计算判定。每次调用从 Hook 诊断获取该次的任务 ID，或用 [recordActivity](../integrations/recall-clients/activity.mjs) 返回的 ID。不要根据最近时间猜测任务。使用调度端固定的客户端身份和独立观察到的请求，不能接受任务文本或模型自称的身份。普通文本无法可靠判断时保留未知。

以下代码展示如何验收结构化配置。由宿主提供本轮输出、独立提取的请求记录和已批准的引用。例中只有一个明确的历史重试配置，当前任务要求 3 次和 2000 毫秒。通用任务可将 `check` 换成测试套件或交付规范的检查结果。

```js
import {isDeepStrictEqual} from 'node:util';
import {observeDelivery, assessDelivery, submitAssessment} from './integrations/recall-clients/assessment.mjs';

export async function verifyRetry({chm, state, project, taskId, consumer, expected, observed, actual}) {
  // expected 来自批准的交付，observed 从真实请求独立提取。
  if (observed?.length && !observeDelivery(chm, state, project, taskId, consumer, expected, observed)) {
    throw Error('request did not match task');
  }
  const {assessment} = await assessDelivery({
    expected, observed,
    attempt: () => ({actual}),
    check: value => isDeepStrictEqual(value, {retries:3, delay_ms:2000}) ? null : 'check current values',
    evaluate: (value, source) => {
      if (!Number.isSafeInteger(value?.retries) || !Number.isSafeInteger(value?.delay_ms)) return 'unknown';
      let old;
      try { old = JSON.parse(source.body).orchard; } catch { return 'unknown'; }
      if (!Number.isSafeInteger(old?.retries) || !Number.isSafeInteger(old?.delay_ms)) return 'unknown';
      return old.retries === value.retries && old.delay_ms === value.delay_ms ? 'matched' : 'contradicted';
    },
  });
  return submitAssessment(chm, state, project, taskId, assessment);
}
```

`expected` 和 `observed` 每项携带 memory_id、source_id、version、harness、scope 及实际交付的 body、hint 或 steps。在宿主内比对内容，传给 CHM 的只有固定元数据。若精简请求中没有可独立关联的身份字段，保持未核实。可选 `retry` 仅在未达要求时重试一次，此时用 `observed: () => finalRequestItems` 提供最终请求。执行失败时由 attempt 返回 `{error:'failed'}`。同一验收重复提交幂等，冲突结果拒绝覆盖。

## CLI、保留期限与边界

```sh
chm --state-dir STATE --json memory activity record --cwd WORKSPACE < capture.json
chm --state-dir STATE --json memory activity observe --project demo --task TASK_ID < observation.json
chm --state-dir STATE --json memory activity assess --project demo --task TASK_ID < assessment.json
chm --state-dir STATE --json memory activity list --project demo
chm --state-dir STATE --json memory activity forget --project demo --task TASK_ID
```

以上重定向使用 Linux shell。record 和 observe 均接收 `{consumer,status,items}`，每项仅含 memory_id、source_id、version、harness、scope、level。observe 要求非空，整组与原任务顺序和内容一致。assess 接收 `{observed,adoption,outcome,attempts}`，有最终请求证据时每项必须提供 memory_id、source_id、version、verdict。无证据时 adoption 为空。命令通过 stdin 读取最多 8 KiB 的 JSON，最多 5 项。

每个项目最近 256 条，30 天后不再显示，下次写入新任务时清除过期记录。可按任务删除。记录仅保存在本机已有库的 task_activity 表，不保存工作路径、提示词、正文、票据、回答或原始会话 ID。元数据可能关联个人活动，应妥善保护状态目录。未映射、库不可用、写入超时等情况可能没有记录，不影响正常召回。此处均为本地报告，拥有本地写权限的人可提交不实观测。记录不参与[签名证据](session-evidence.md)、排序、休眠或授权。

## 本机复验

- [三宿主探针](../scripts/compat/activity-hosts.mjs) 用独立临时配置和回环模拟服务核对真实首轮请求。沿用 [DSH 环境](dsh-host.md) 的 CHM_DSH_CLI，并准备 Claude Code 与 Codex。运行 `node scripts/compat/activity-hosts.mjs CHM_EXE`。每个客户端只启动一次，核对精确来源、正文、版本和各自任务的消费方，保留待评估。
- [本机模型实验](../scripts/compat/activity-trial.mjs) 使用 Codex 适配器和本机 llama.cpp。运行 `node scripts/compat/activity-trial.mjs CHM_EXE SERVER MODEL`，或加 `--audit` 代替 SERVER MODEL 仅核对流程。四道合成题检查新旧版本、当前指令覆盖以及没有可用记忆的情况。模型不运行实际工程命令。测试语料很小，不能据此估计日常项目的质量提升。

### 验收结果

Windows x64，Node 24.15.0。Claude Code 2.1.220、Codex CLI 0.153.4 和 DSH 0.1.0-rc.8 均在独立临时环境中发出带同一 DSH 来源的请求，三个任务的消费方和来源均与回环观察相符。此阶段使用模拟模型。

[独立的本地模型结果](activity-trial-windows.json)使用 Qwen2.5-0.5B-Instruct Q4_K_M，温度 0、种子 42。通过 Codex 适配器运行，未启动 Codex CLI。四个合成任务的最终 JSON 均通过独立目标值检查，无重试。

| 情景 | 期望重试次数和间隔 | 历史条件 | 任务结果 |
| --- | --- | --- | --- |
| 原始记忆 | 4 次，750 ms | 吻合 | 通过 |
| 相同问题，来源改为 v2 | 2 次，500 ms | 吻合 | 通过 |
| 本轮明确覆盖 v2 | 3 次，2000 ms | 相悖 | 通过 |
| 无命中，只有本轮要求 | 3 次，2000 ms | 无召回 | 通过 |
