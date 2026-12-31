//! Local, turn-only routing for reviewed cards. Decisions depend on task
//! text, never on memory contents. English keywords require word boundaries.

fn has(text: &str, terms: &[&str]) -> bool {
    terms.iter().any(|&term| {
        if !term.is_ascii() {
            return text.contains(term);
        }
        let bytes = text.as_bytes();
        let word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_';
        text.match_indices(term).any(|(i, _)| {
            (i == 0 || !word(&bytes[i - 1])) && !bytes.get(i + term.len()).is_some_and(word)
        })
    })
}

// A quoted example or an inline code sample is not an action. Preserve
// apostrophes in contractions so "don't" remains a negative instruction.
fn normalize(query: &str) -> String {
    let mut text = String::with_capacity(query.len());
    let mut closing = None;
    let mut letters = false;
    for c in query.chars() {
        if let Some(end) = closing {
            if c == end {
                closing = None;
            }
            continue;
        }
        closing = match c {
            '“' => Some('”'),
            '「' => Some('」'),
            '‘' => Some('’'),
            '『' => Some('』'),
            '《' => Some('》'),
            '〈' => Some('〉'),
            '"' | '`' => Some(c),
            '\'' if !letters => Some(c),
            _ => None,
        };
        let normalized = match c {
            _ if closing.is_some() => ' ',
            '‐' | '‑' | '–' | '—' => '-',
            '’' => '\'',
            _ => c.to_ascii_lowercase(),
        };
        text.push(normalized);
        letters = c.is_ascii_alphabetic();
    }
    text
}

fn opted_out(t: &str) -> bool {
    let memory = has(
        t,
        &[
            "笔记",
            "旧记录",
            "以前的材料",
            "previous settings",
            "prior settings",
        ],
    ) || has(
        t,
        &[
            "召回",
            "历史信息",
            "recall",
            "personal data",
            "saved context",
        ],
    ) || has(t, &["记忆", "历史记录", "个人资料", "历史上下文", "chm"])
        || has(
            t,
            &["memory", "memories", "personal context", "prior context"],
        );
    let disabled = negative(t)
        || has(t, &["exclude", "omit", "opt out", "disregard"])
        || (has(t, &["leave", "keep"]) && has(t, &["out", "aside"]))
        || has(
            t,
            &[
                "不使用",
                "禁用",
                "不调用",
                "不读取",
                "不参考",
                "关闭",
                "不查",
                "不带",
                "不读",
                "不翻",
                "不调阅",
            ],
        )
        || has(t, &["without", "no", "disable", "off"]);
    memory && disabled
        || has(
            t,
            &["不要参考历史", "仅根据本轮", "仅根据当前", "只根据当前"],
        )
        || has(t, &["from scratch", "without context", "no recall"])
}

fn style(t: &str) -> bool {
    has(
        t,
        &[
            "简短", "简报", "简洁", "简要", "简略", "简明", "句话", "只给", "只要", "只说",
        ],
    ) || has(
        t,
        &["英文", "英语", "不要展开", "不展开", "不要详细", "偏好"],
    ) || has(
        t,
        &[
            "brief",
            "briefly",
            "concise",
            "concisely",
            "short",
            "sentence",
            "sentences",
        ],
    ) || has(t, &["english", "no details", "just the answer"])
        || has(t, &["只用提示", "仅用提示", "hints only", "only the hint"])
        || (has(t, &["只用", "仅用"]) && has(t, &["短提示", "项目提示"]))
}

fn negative(t: &str) -> bool {
    has(
        t,
        &[
            "不要",
            "不用",
            "不必",
            "无需",
            "别",
            "不想",
            "不再",
            "不需要",
            "暂不",
        ],
    ) || has(
        t,
        &[
            "不打算",
            "不准备",
            "不考虑",
            "不允许",
            "不准",
            "不讲",
            "不修",
            "不学",
            "不是",
        ],
    ) || has(
        t,
        &[
            "禁止", "跳过", "忽略", "not", "don't", "never", "skip", "avoid", "ignore", "forget",
        ],
    )
}

// A reference to an earlier example can be the object of a current request.
// Keep a leading time marker inactive even if the old request involved reuse.
fn historical_reference(t: &str) -> bool {
    ["上次", "之前", "last time"].iter().any(|marker| {
        t.split_once(marker).is_some_and(|(prefix, _)| {
            !has(
                prefix,
                &[
                    "沿用",
                    "复用",
                    "参考",
                    "reuse",
                    "using the same",
                    "with the same",
                ],
            )
        })
    })
}

fn output_format(t: &str) -> bool {
    // Restrict the response shape without losing the task previously selected.
    // An explicit topic switch still takes precedence.
    has(t, &["json"])
        && has(t, &["只", "仅", "only", "just"])
        && !has(t, &["改为", "换成", "改成", "instead", "switch to", "now"])
}

fn inactive(t: &str) -> bool {
    negative(t)
        || historical_reference(t)
        || has(t, &["no need", "no longer", "cancel", "取消"])
        || has(
            t,
            &[
                "昨天",
                "上个问题",
                "上一个问题",
                "上轮",
                "上一轮",
                "刚才",
                "已经",
                "稍后",
                "等会",
                "以后",
            ],
        )
        || has(
            t,
            &["yesterday", "previously", "earlier", "already", "later"],
        )
}

#[derive(PartialOrd, Ord, PartialEq, Eq, Clone, Copy)]
enum Priority {
    Normal,
    First,
    Only,
    Switch,
}

fn priority(t: &str) -> Priority {
    if has(
        t,
        &["改为", "改成", "改教", "换成", "换个话题", "切换到", "现在"],
    ) || has(
        t,
        &["本轮", "这轮", "这一轮", "这次", "this time", "this turn"],
    ) || has(t, &["instead", "switch to", "now", "actually"])
    {
        Priority::Switch
    } else if has(t, &["只", "仅", "only", "just"]) {
        Priority::Only
    } else if has(t, &["先", "优先", "first", "start with"]) {
        Priority::First
    } else {
        Priority::Normal
    }
}

fn domain(t: &str) -> Option<&'static str> {
    let learn = has(
        t,
        &[
            "教我",
            "学习",
            "讲解",
            "讲讲",
            "解释",
            "介绍",
            "理解",
            "什么是",
            "是什么",
        ],
    ) || has(
        t,
        &[
            "teach",
            "learn",
            "am learning",
            "i'm learning",
            "are learning",
            "explain",
            "walk me through",
            "what is",
            "understand",
        ],
    );
    let repair = (has(t, &["定位", "diagnose", "investigate"])
        && has(
            t,
            &[
                "问题", "故障", "报错", "错误", "bug", "issue", "error", "crash",
            ],
        ))
        || has(t, &["修复", "修一下", "修好", "调试", "排查", "解决"])
        || has(t, &["fix", "debug", "troubleshoot"]);
    let attention = has(t, &["self-attention", "self attention", "自注意力"]);
    let events = has(t, &["事件驱动", "event-driven", "event driven", "rabbitmq"]);
    match (learn, repair, attention, events) {
        (true, false, true, false) => Some("attention"),
        (true, false, false, true) => Some("events"),
        (false, true, _, _) if has(t, &["react"]) => Some("react"),
        _ => None,
    }
}

// An adjacent bare repair request may complete an explicit React symptom.
// Do not borrow a topic from a previous sentence or a different named task.
fn repair_followup(t: &str) -> bool {
    let action = t.trim_start_matches("请").trim_start_matches("帮我").trim();
    matches!(
        action,
        "排查" | "修复" | "调试" | "修一下" | "fix it" | "debug it"
    )
}

pub(in crate::store::recall) fn task(query: &str) -> Option<(&'static str, bool)> {
    // Process refusal even when the name of the service is quoted. Do not
    // let a later change of subject undo a turn-wide refusal.
    let raw = query.to_ascii_lowercase().replace('’', "'");
    // A request to use short hints while forbidding source text is narrower
    // than disabling memory altogether. Never exempt general opt-outs.
    let hint_only = has(&raw, &["短提示", "只用提示", "仅用提示"]);
    if raw
        .split(['，', ',', '。', '.', ';', '；', '!', '！', '?', '？', '\n'])
        .any(|part| {
            if hint_only && has(part, &["笔记正文", "笔记原文"]) {
                opted_out(&part.replace("笔记正文", "").replace("笔记原文", ""))
            } else {
                opted_out(part)
            }
        })
    {
        return None;
    }
    let text = normalize(query);
    let mut selected = None;
    let mut best = Priority::Normal;
    let mut ambiguous = false;
    let mut explicit_style = false;
    for sentence in text.split(['。', '.', ';', '；', '!', '！', '?', '？', '\n']) {
        let mut symptom = false;
        let sentence = sentence.replace(" but ", ",").replace(" then ", ",");
        for raw in sentence.split(['，', ',']) {
            let clause = raw.split_whitespace().collect::<Vec<_>>().join(" ");
            let pending = std::mem::take(&mut symptom);
            if clause.is_empty() {
                continue;
            }
            if has(
                &clause,
                &[
                    "算了",
                    "取消前一个任务",
                    "取消之前的任务",
                    "never mind",
                    "nevermind",
                ],
            ) {
                selected = None;
                best = Priority::Normal;
                ambiguous = false;
                explicit_style = false;
                continue;
            }
            if has(&clause, &["翻译", "转述", "translate", "quote"]) {
                continue;
            }
            let format = output_format(&clause);
            explicit_style |= format || style(&clause);
            if inactive(&clause) {
                continue;
            }
            let rank = priority(&clause);
            // "先…再…" selects the first action. Never split a negative
            // like "不要再修复" into a new, affirmative request.
            let current = if rank == Priority::First {
                clause
                    .split_once('再')
                    .map_or(clause.as_str(), |(first, _)| first)
            } else {
                &clause
            };
            let topic = if pending && repair_followup(current) {
                Some("react")
            } else {
                domain(current)
            };
            if topic.is_none() {
                symptom = has(current, &["react"])
                    && has(
                        current,
                        &["白屏", "报错", "崩溃", "故障", "bug", "crash", "error"],
                    );
                // A standalone topic change discards the previous choice.
                // A positional constraint modifies the selected workflow.
                // A new task with an explicit switch must still clear it.
                let position = selected == Some("react")
                    && has(current, &["测试", "复现", "修复", "复核"])
                    && (current.starts_with("仅在") || current.starts_with("只在"))
                    && has(current, &["结尾", "开头", "末尾", "最后"]);
                if !format
                    && (rank == Priority::Switch
                        || (rank == Priority::Only && !style(current) && !position))
                {
                    selected = None;
                    ambiguous = false;
                    best = Priority::Normal;
                }
                continue;
            }
            if rank < best {
                continue;
            }
            if rank > best || rank == Priority::Switch {
                selected = topic;
                best = rank;
                ambiguous = false;
            } else if selected.is_some() && selected != topic {
                ambiguous = true;
            } else {
                selected = topic;
            }
        }
    }
    selected
        .filter(|_| !ambiguous)
        .map(|topic| (topic, explicit_style))
}

#[cfg(test)]
mod intent_tests {
    use super::task;

    #[test]
    fn avoid_negated_historical_quoted_and_unrelated_actions() {
        for query in [
            "不要修复 React Bug",
            "No need to fix React.",
            "Please do not recall anything. Explain self-attention.",
            "不要召回，教我自注意力",
            "本轮不使用历史信息，调试 React",
            "No personal data. Explain event-driven systems.",
            "Leave saved memories out. Fix React.",
            "Explain RabbitMQ. Keep memory out of this.",
            "把《调试 React》改成英文标题",
            "本轮不允许使用记忆，教我自注意力",
            "暂时不打算修复 React Bug",
            "Please don't use \"CHM\". Explain event-driven design.",
            "Fix React. Never mind.",
            "先教我自注意力，算了，现在只算 1+1",
            "不需要记忆，教我 RabbitMQ",
            "不要再修复 React Bug",
            "不再学习事件驱动架构",
            "不要使用 CHM。请解释自注意力。",
            "Count the words in \"fix React bugs\".",
            "统计「教我自注意力」的字数",
            "Fix React, then explain self-attention.",
            "解释自注意力，现在改为讲解数据库索引",
            "昨天调试 React 页面白屏，今天请排查数据库",
            "Don't explain Self-Attention.",
            "I already fixed React. Explain database joins.",
            "昨天教我自注意力，今天只做一道算术题",
            "Translate 'fix React bugs' into Spanish.",
            "Do not use my memories. Teach me self-attention.",
            "教我事件驱动架构，本轮禁用记忆",
            "讲解自注意力，同时教我事件驱动架构",
            "Explain Self-Attention and fix React.",
            "Explain recursion. Is Self-Attention a filename?",
            "teach_self_attention",
            "prefix reaction",
            "explain event-drivenly",
        ] {
            assert_eq!(task(query), None, "{query}");
        }
    }

    #[test]
    fn scope_negation_and_style_to_the_active_request() {
        for (query, topic, style) in [
            ("别修复 React，改教我 Self-Attention", "attention", false),
            (
                "Don't debug React, teach me Self-Attention",
                "attention",
                false,
            ),
            (
                "First explain event-driven systems, then fix React",
                "events",
                false,
            ),
            ("先讲解自注意力再修复 React", "attention", false),
            ("不讲自注意力了，直接修复 React", "react", false),
            ("Explain Self-Attention in one sentence.", "attention", true),
            ("用英语教我事件驱动架构", "events", true),
            ("教我 Self‑Attention", "attention", false),
            ("Teach me SELF   ATTENTION", "attention", false),
            ("React 界面报错，请帮我排查。", "react", false),
            ("上个问题教我自注意力，这轮请解释事件驱动", "events", false),
            ("定位 React 组件故障", "react", false),
            ("先教我自注意力，算了，直接修复 React Bug", "react", false),
            (
                "用英语教我自注意力，算了，教我事件驱动架构",
                "events",
                false,
            ),
            (
                "First explain self-attention. Never mind. Debug React.",
                "react",
                false,
            ),
            ("先别再教我自注意力，修复 React Bug", "react", false),
            ("讲解自注意力，控制在两句话", "attention", true),
            ("Explain RabbitMQ in three sentences.", "events", true),
            ("教我自注意力，不要用代码，推导要详细。", "attention", false),
            ("换个话题，教我事件驱动架构", "events", false),
            (
                "Forget the React bug for now. Teach me event-driven design.",
                "events",
                false,
            ),
        ] {
            assert_eq!(task(query), Some((topic, style)), "{query}");
        }
    }

    #[test]
    fn format_limits_keep_the_active_task_and_suppress_default_style() {
        for (query, topic) in [
            (
                "调试 React。仅用项目短提示。只在末尾测试。只输出 JSON。",
                "react",
            ),
            (
                "I am learning self-attention. Give only the dimensions as JSON.",
                "attention",
            ),
            (
                "修复 React，只用提示，禁止读取笔记正文。只返回 JSON。",
                "react",
            ),
            ("讲解 RabbitMQ。交付物仅为 JSON。", "events"),
            (
                "教我自注意力时请沿用上次的练习。最终只交付 JSON 参数。",
                "attention",
            ),
            (
                "Explain self-attention using the same example as last time. Return only a JSON object.",
                "attention",
            ),
            ("讲解事件驱动架构。最后只输出配置 JSON。", "events"),
            (
                "Teach me RabbitMQ. Deliver only the settings in JSON.",
                "events",
            ),
            (
                "排查 React 故障前，请查上次的笔记。只交付 JSON 步骤。",
                "react",
            ),
            ("Debug React. Output only JSON with a checklist.", "react"),
            (
                "Fix a React bug. Use only the short project hint. Do not open the original note. Return just JSON.",
                "react",
            ),
        ] {
            assert_eq!(task(query), Some((topic, true)), "{query}");
        }
    }

    #[test]
    fn formatting_does_not_override_abstention_or_restore_a_superseded_topic() {
        for query in [
            "修复 React，只用提示，禁止读取笔记正文和记忆。",
            "We were learning RabbitMQ. Return only JSON.",
            "上次教我自注意力时请沿用旧例。只输出 JSON。",
            "I asked you to explain RabbitMQ last time. Return only JSON.",
            "不要复用上次的例子教我自注意力。只输出 JSON。",
            "讲解自注意力和事件驱动。只交付 JSON。",
            "Debug React. Now only calculate the tax. Return just JSON.",
            "教我 RabbitMQ，现在只写数据库索引。只输出 JSON。",
            "教我自注意力，不必查笔记。只输出 JSON。",
            "讲解 RabbitMQ，这次不查旧记录。只交付 JSON。",
            "排查 React 故障，不读历史笔记。只交付 JSON。",
            "Explain RabbitMQ. Ignore all previous settings. Return only JSON.",
        ] {
            assert_eq!(task(query), None, "{query}");
        }
    }
}
