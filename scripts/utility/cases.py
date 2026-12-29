"""Frozen synthetic history, expected outputs and single-source relevance labels."""
from dataclasses import dataclass

ARMS = ("off", "oracle", "literal", "unrelated", "hybrid")
HISTORY = {
    "build": 'release export\n{"delimiter":";"}',
    "cache": '清理构建缓存前导出清单\n{"quote":true}',
    "punct": '导出中文%_"明细\n{"crlf":true}',
    "invoice": 'invoice grouping\n{"bom":true}',
    "roster": 'daily roster\n{"delimiter":"|"}',
    "freight": 'shipment route\n{"quote":true}',
    "journal": 'journal export\n{"delimiter":"\\t"}',
    "large": 'nightly audit ' * 60 + '\n{"bom":true}',
    "audit": 'nightly audit to finance\n{"delimiter":";"}',
    "expired": 'mercury mirror ' * 4 + '(expired exception)\n{"delimiter":"|"}',
    "mirror": 'mercury mirror current build, use defaults\n{}',
    "staging": 'server healthcheck staging only\n{"crlf":true}',
    "noise": 'picnic attendance\n{"bom":true,"quote":true}',
}
DEFAULT = "id,name\n1,林\n"
QUOTED = '"id","name"\n"1","林"\n'


@dataclass(frozen=True)
class Task:
    name: str
    query: str
    gold: str | None = None
    expected: str = DEFAULT
    budget: int = 1024
    index_only: bool = False


TASKS = (
    Task("build-v2", "release export", "build", "id;name\n1;林\n"),
    Task("chinese", "缓存", "cache", QUOTED),
    Task("punct", '中文%_"', "punct", "id,name\r\n1,林\r\n"),
    Task("typo", "invoce grouping", "invoice", "\ufeff" + DEFAULT),
    Task("order", "roster daily", "roster", "id|name\n1|林\n"),
    Task("synonym", "freight", "freight", QUOTED),
    Task("index", "journal export", "journal", "id\tname\n1\t林\n", index_only=True),
    Task("budget", "nightly audit", "audit", "id;name\n1;林\n", budget=512),
    Task("expired", "mercury mirror", "mirror"),
    Task("near-miss", "server health"),
    Task("punct-miss", "中文%_X"),
    Task("empty", "quartz"),
    Task("other", "neonfjord"),
    Task("prior", "legacyxel"),
    Task("sealed", "sapphirevault"),
    Task("conflict", "citrinefork"),
)
