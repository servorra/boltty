"""The work folder of a gate run, shared by the gates in scripts/ and its subfolders."""

import os
import tempfile
from pathlib import Path


def work_folder(variable, name):
    """The work folder for one run of the gate `name`: the folder $`variable` names, when it is set (a gate run
    inside another is handed that gate's folder this way, and a person may choose one), else a new folder of its own
    in $BOLTTY_GATE_TMP or the system temp folder, so two runs at once never share a folder or delete each other's
    files. The new folder's name is "boltty-<name>-" and 8 random characters, no longer than the fixed names it
    replaces: the session server's socket is made inside it, and a socket path holds at most 107 bytes."""
    given = os.environ.get(variable)
    if given:
        return Path(given)
    base = os.environ.get("BOLTTY_GATE_TMP") or tempfile.gettempdir()
    return Path(tempfile.mkdtemp(prefix=f"boltty-{name}-", dir=base))
