use super::task;

#[test]
fn avoid_negated_historical_quoted_and_unrelated_actions() {
    for query in [
        "不要修复 React Bug",
        "No need to fix React.",
        "Fix React. Do not read past notes.",
        "Debug React without my previous notes.",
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
