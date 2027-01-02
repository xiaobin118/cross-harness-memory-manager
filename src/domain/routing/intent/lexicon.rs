//! Recognize turn-wide exclusions and classify a single clause at a time.
//! No project, memory contents or routing history are consulted here.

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
pub(super) fn normalize(query: &str) -> String {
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
            "past notes",
            "previous notes",
            "prior notes",
            "saved notes",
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

pub(super) fn style(t: &str) -> bool {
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
pub(super) enum Priority {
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

pub(super) fn refuses_memory(query: &str) -> bool {
    // Process refusal even when the name of the service is quoted. Do not
    // let a later change of subject undo a turn-wide refusal.
    let raw = query.to_ascii_lowercase().replace('’', "'");
    // A request to use short hints while forbidding source text is narrower
    // than disabling memory altogether. Never exempt general opt-outs.
    let hint_only = has(&raw, &["短提示", "只用提示", "仅用提示"]);
    raw.split(['，', ',', '。', '.', ';', '；', '!', '！', '?', '？', '\n'])
        .any(|part| {
            if hint_only && has(part, &["笔记正文", "笔记原文"]) {
                opted_out(&part.replace("笔记正文", "").replace("笔记原文", ""))
            } else {
                opted_out(part)
            }
        })
}

pub(super) enum Action {
    Cancel,
    Ignore,
    Select(Priority, &'static str),
    Other {
        symptom: bool,
        redirect: bool,
        position: bool,
    },
}

pub(super) struct Clause {
    pub(super) explicit_style: bool,
    pub(super) action: Action,
}

pub(super) fn classify(clause: &str, previous_symptom: bool) -> Clause {
    let plain = |action| Clause {
        explicit_style: false,
        action,
    };
    if clause.is_empty() {
        return plain(Action::Ignore);
    }
    if has(
        clause,
        &[
            "算了",
            "取消前一个任务",
            "取消之前的任务",
            "never mind",
            "nevermind",
        ],
    ) {
        return plain(Action::Cancel);
    }
    if has(clause, &["翻译", "转述", "translate", "quote"]) {
        return plain(Action::Ignore);
    }
    let format = output_format(clause);
    let explicit_style = format || style(clause);
    let marked = |action| Clause {
        explicit_style,
        action,
    };
    if inactive(clause) {
        return marked(Action::Ignore);
    }
    let rank = priority(clause);
    // "先…再…" selects the first action. Never split a negative
    // like "不要再修复" into a new, affirmative request.
    let current = if rank == Priority::First {
        clause.split_once('再').map_or(clause, |(first, _)| first)
    } else {
        clause
    };
    let topic = if previous_symptom && repair_followup(current) {
        Some("react")
    } else {
        domain(current)
    };
    if let Some(topic) = topic {
        return marked(Action::Select(rank, topic));
    }
    let symptom = has(current, &["react"])
        && has(
            current,
            &["白屏", "报错", "崩溃", "故障", "bug", "crash", "error"],
        );
    let position = rank == Priority::Only
        && has(current, &["测试", "复现", "修复", "复核"])
        && (current.starts_with("仅在") || current.starts_with("只在"))
        && has(current, &["结尾", "开头", "末尾", "最后"]);
    let redirect =
        !format && (rank == Priority::Switch || (rank == Priority::Only && !style(current)));
    marked(Action::Other {
        symptom,
        redirect,
        position,
    })
}
