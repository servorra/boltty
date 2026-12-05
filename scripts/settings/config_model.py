"""What Settings stores for each control, and how the gates read the config file back.

The stored value of a row comes from rows.json (the answers file's key list). `value_for` and `option_for` are the
two directions of a segmented row (a row's `values` list, where it has one, names what each option stores);
`coerce` turns the text of a field into the stored value; `read_config` reads the config file the window writes,
JSON or the XML of today's config.xml (one element per setting), with a parser of its own. A stepper row and a menu
row store what rows.json's `expect` names directly: a number, and the family picked.
"""

import json
from pathlib import Path
from xml.etree import ElementTree

ROWS = json.loads(
    (Path(__file__).resolve().parent / "rows.json").read_text(encoding="utf-8")
)["rows"]


# A table of the file whose entries rows name by a dotted key.
TABLES = ("terminal_colors",)
# The tools panel's list, whose rows are switches keyed tools.NAME, and what the list holds while the file has none.
TOOLS = ("files", "changes", "recent", "agents")


def row_for(label):
    return next(r for r in ROWS if r["label"] == label)


def value_for(row, option):
    """The value a chosen segment option stores."""
    options = row["options"]
    if "values" in row:
        return row["values"][options.index(option)]
    if row["key"] == "theme":
        return "system" if option == "On" else "dark"
    if row["key"] == "new_window_panes":
        return options.index(option) + 1
    if isinstance(row["initial"], bool):
        return option == options[0]
    return option.lower()


def option_for(row, value):
    """The segment option a stored value stands for."""
    options = row["options"]
    if "values" in row:
        return options[row["values"].index(value)]
    if row["key"] == "theme":
        return "On" if value == "system" else "Off"
    if row["key"] == "new_window_panes":
        return options[int(value) - 1]
    if isinstance(row["initial"], bool):
        return options[0] if value else options[1]
    return next(o for o in options if o.lower() == str(value))


def coerce(row, text):
    """The stored value of a field's text: a list's names, or a number where the setting's initial value is one."""
    if holds_list(row):
        return text.split()
    initial = row["initial"]
    if isinstance(initial, bool) or not isinstance(initial, (int, float)):
        return text
    number = float(text)
    return int(number) if isinstance(initial, int) and number == int(number) else number


def display_text(value):
    """The text a field shows for a stored value: a whole number without a trailing ".0", a list's names
    separated by spaces."""
    if isinstance(value, list):
        return " ".join(value)
    if isinstance(value, float) and value == int(value):
        return str(int(value))
    return str(value)


def parse_scalar(text):
    if text in ("true", "false"):
        return text == "true"
    for kind in (int, float):
        try:
            return kind(text)
        except ValueError:
            continue
    return text


def read_config(path):
    """The config file's settings as {key: value}: the scalars; each entry of a table in TABLES under its dotted key,
    its ansi list as ansi.0 and on; and tools.NAME, whether the tools list holds NAME (the other structured settings are
    not in rows.json)."""
    path = Path(path)
    if path.suffix == ".json":
        values = json.loads(path.read_text(encoding="utf-8"))
        tables = {table: values.pop(table, None) or {} for table in TABLES}
        tools = values.pop("tools", None)
    else:
        root = ElementTree.fromstring(path.read_text(encoding="utf-8"))
        values = {
            child.tag: parse_scalar((child.text or "").strip())
            for child in root
            if len(child) == 0 and child.tag != "tools"
        }
        tables = {table: {} for table in TABLES}
        for table, entries in tables.items():
            for child in root.findall(f"{table}/*"):
                text = (child.text or "").strip()
                entries[child.tag] = [(c.text or "").strip() for c in child] if len(child) else parse_scalar(text)
        found = root.find("tools")
        tools = None if found is None else [(child.text or "").strip() for child in found]
    for table, entries in tables.items():
        for name, value in entries.items():
            if isinstance(value, list):
                values.update({f"{table}.{name}.{n}": item for n, item in enumerate(value)})
            else:
                values[f"{table}.{name}"] = value
    values.update({f"tools.{name}": tools is None or name in tools for name in TOOLS})
    return values


def nested(values):
    """{key: value} as the file holds it: a dotted key becomes an entry of its table (name.N a place in a list), and
    the tools.NAME switches that are on become the tools list."""
    out, lists, tools = {}, {}, {}
    for key, value in values.items():
        table, _, name = key.partition(".")
        if table == "tools" and name:
            tools[name] = value
        elif table in TABLES and name:
            name, _, place = name.partition(".")
            if place:
                lists.setdefault((table, name), {})[int(place)] = value
            else:
                out.setdefault(table, {})[name] = value
        else:
            out[key] = value
    for (table, name), places in lists.items():
        out.setdefault(table, {})[name] = [places[n] for n in sorted(places)]
    if tools:
        out["tools"] = [name for name in TOOLS if tools.get(name)]
    return out


def write_config(path, values):
    Path(path).write_text(json.dumps(nested(values), indent=1) + "\n", encoding="utf-8")


def holds_list(row):
    """Whether the setting is a list (its `expect` is one), which a field shows as names separated by spaces."""
    return isinstance(row.get("expect"), list)


def initial_config():
    """The config a round trip starts from. The file takes a list setting only as a list, and refuses the whole of
    itself for a string."""
    return {row["key"]: row["initial"].split() if holds_list(row) else row["initial"] for row in ROWS}
