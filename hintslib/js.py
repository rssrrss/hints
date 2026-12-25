"""The JavaScript run inside the page, kept as plain .js files next to this module."""
from pathlib import Path

_DIR = Path(__file__).parent / "js"
_cache = {}

def _read(name):
    if name not in _cache:
        _cache[name] = (_DIR / f"{name}.js").read_text()
    return _cache[name]

def scan(kind):
    """Expression that lists the targets of one kind (links, blocks, words, scroll) in the visible tab."""
    return "(() => {" + _read("pre") + _read(kind) + "})()"

def render(name, **values):
    """A script with {{placeholders}} filled in."""
    s = _read(name)
    for key, value in values.items():
        s = s.replace("{{%s}}" % key, str(value))
    return s
