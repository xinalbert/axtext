_DIGITS = "0123456789"
_KEY_CHARS = _DIGITS + "abcdefghijklmnopqrstuvwxyz_-"
_PDB_ASCII = "".join([chr(value) for value in range(32, 127)])
_PDB_AMINO_ACIDS = "ALA ARG ASN ASP CYS GLN GLU GLY HIS ILE LEU LYS MET PHE PRO SER THR TRP TYR VAL".split()
_PDB_NONSTANDARD = {"MSE": "MET", "SEP": "SER", "TPO": "THR", "PTR": "TYR", "SEC": "", "PYL": ""}
_PDB_VARIANTS = {"ASH": "ASP", "GLH": "GLU", "LYN": "LYS", "CYM": "CYS", "CYX": "CYS",
                 "HID": "HIS", "HIE": "HIS", "HIP": "HIS", "HSD": "HIS", "HSE": "HIS", "HSP": "HIS"}
_PDB_CAPS = {"ACE": "N", "NME": "C", "NH2": "C"}
_PDB_BACKBONE = ("N", "CA", "C")
_REPORT_LIMIT = 20
_GRO_ISSUES = {
    "empty": ("No GRO frames found.", "未找到 GRO 帧。"),
    "missing_count": ("Add the atom count on the line after this title.", "请在标题下一行补上原子数。"),
    "bad_count": ("The atom count must be a nonnegative integer.", "原子数应为非负整数。"),
    "short_frame": ("Fewer atom rows than declared here. Check the count and the end of the frame.", "原子记录少于此处声明的数量，请核对原子数和帧尾。"),
    "missing_box": ("Add the box dimensions after the last atom row.", "请在最后一条原子记录后补上盒子尺寸。"),
    "bad_box": ("Enter 3 or 9 finite box components separated by spaces. Also check the declared atom count.", "盒子应给出 3 个或 9 个以空格分隔的有限实数，也请核对声明的原子数。"),
    "short_atom": ("Use four 5-column ASCII fields before the coordinates.", "坐标前应有四个 5 列宽的 ASCII 字段。"),
    "bad_residue": ("Put the residue number in columns 1–5.", "请把残基序号放在第 1–5 列。"),
    "bad_serial": ("Put the atom number in columns 16–20.", "请把原子序号放在第 16–20 列。"),
    "missing_resname": ("Put the residue name in columns 6–10.", "请把残基名称放在第 6–10 列。"),
    "missing_atomname": ("Put the atom name in columns 11–15.", "请把原子名称放在第 11–15 列。"),
    "bad_coordinates": ("Use three aligned coordinates, optionally followed by three velocities.", "请写入三个定宽坐标，之后可跟三个速度分量。"),
    "bad_velocity": ("Use the coordinate field width and one more decimal place for velocities.", "速度应与坐标字段等宽，并多保留一位小数。"),
}
_LAMMPS_UNITS = ("lj", "real", "metal", "si", "cgs", "electron", "micro", "nano")
_NAMELIST_NUMBERS = {
    "cntrl": {"nstlim": "nonnegative-int", "maxcyc": "nonnegative-int", "dt": "real"},
    "system": {"nat": "positive-int", "ntyp": "positive-int", "ecutwfc": "real", "ecutrho": "real"},
}
_QE_GROUP_ORDER = {"control": 0, "system": 1, "electrons": 2, "ions": 3, "cell": 4}
_QE_CARDS = ("ATOMIC_SPECIES", "ATOMIC_POSITIONS", "K_POINTS", "ADDITIONAL_K_POINTS", "CELL_PARAMETERS",
             "CONSTRAINTS", "OCCUPATIONS", "ATOMIC_FORCES", "ATOMIC_VELOCITIES", "SOLVENTS", "HUBBARD")
_QE_K_POINTS = ("tpiba", "automatic", "crystal", "gamma", "tpiba_b", "crystal_b", "tpiba_c", "crystal_c")
_MDP_INTEGER_KEYS = ("nsteps", "nstlist", "nstlog", "nstenergy", "nstxout", "nstvout", "nstxout-compressed", "gen-seed")
_MDP_REAL_KEYS = ("dt", "emtol", "emstep", "rlist", "rcoulomb", "rvdw", "gen-temp")
_MDP_DYNAMICS = ("md", "md-vv", "md-vv-avek", "sd", "bd")
_MDP_TYPO_KEYS = {"nstep": "nsteps", "tc-grp": "tc-grps", "tc-grups": "tc-grps", "reft": "ref-t", "taut": "tau-t"}
_PACKMOL_VOLUMES = {"box": 6, "cube": 4, "sphere": 4, "ellipsoid": 7, "cylinder": 8}
_PACKMOL_SURFACES = {"plane": 4, "xygauss": 6}
_PACKMOL_FILETYPES = ("pdb", "xyz", "tinker")
# Recognized directives whose arguments are outside the local check.
_PACKMOL_OTHER_DIRECTIVES = """short_tol_dist short_tol_scale center centerofmass constrain_rotation
radius fscale short_radius short_radius_scale resnumbers connect changechains chain discale maxit fbins
maxmove add_amber_ter amber_ter_preserve sidemax randominitialpoint restart_from restart_to nloop
nloop0 writeout hexadecimal_indices writebad iprint1 iprint2 writecrd segid non_standard_conect
ignore_conect chkgrad""".split()
_PACKMOL_TYPO_DIRECTIVES = {"insdie": "inside", "ouside": "outside", "strucutre": "structure", "filetpye": "filetype"}
_PML_FILE_COMMANDS = {"load": "load filename", "run": "run filename", "save": "save filename", "@": "@filename"}
_CXC_FILE_COMMANDS = {"open": "open filename", "save": "save filename", "runscript": "runscript filename"}
_PML_OPEN_DELIMITER = {")": "(", "]": "[", "}": "{"}

def _tr(english, chinese):
    return chinese if locale() == "zh-CN" else english


def _integer(value):
    digits = value[1:] if value[:1] in ("+", "-") else value
    if not digits or digits.strip(_DIGITS):
        return None
    number = parse_number(value)
    return number if type(number) == "int" else None

def _fortran_number(value):
    return parse_number(value.replace("D", "e").replace("d", "e"))

def _diagnostic(report, level, line, message, columns = (None, None)):
    report[level] += 1
    if len(report["lines"]) < _REPORT_LIMIT:
        report["lines"].append((level.lower(), line, message, columns))

def _report():
    return {"Error": 0, "Warning": 0, "lines": [], "notes": [], "note_count": 0}

def _note(report, line, message):
    report["note_count"] += 1
    if len(report["notes"]) < _REPORT_LIMIT:
        report["notes"].append((line, message))

def _finish(report, summary):
    clear_diagnostic_marks()
    for level, line, message, columns in report["lines"]:
        start, end = columns
        diagnostic(level, message, line if line else None, start, end_column = end)
    hidden = report["Error"] + report["Warning"] - len(report["lines"])
    if hidden:
        print(_tr("{} more diagnostics omitted.", "另有 {} 条诊断未显示。").format(hidden))
    for line, message in report["notes"]:
        diagnostic("info", message, line)
    if report["note_count"] > len(report["notes"]):
        print(_tr("{} more notes omitted.", "另有 {} 条提示未显示。").format(report["note_count"] - len(report["notes"])))
    print(_tr("{} | Errors: {} | Warnings: {}", "{} | 错误：{} | 警告：{}").format(summary, report["Error"], report["Warning"]))

def gro_check():
    """Check GROMACS GRO coordinates, optional velocities, atom counts and box vectors."""
    report = _report()
    frames, errors, issues = _check_gro(text(), _REPORT_LIMIT)
    for line, code, span in issues:
        english, chinese = _GRO_ISSUES[code]
        start, end = span
        columns = (start, end) if start and end > start else (None, None)
        _diagnostic(report, "Error", line, _tr(english, chinese), columns)
    report["Error"] = errors
    _finish(report, _tr("GROMACS GRO | Frames: {}", "GROMACS GRO | 帧数：{}").format(frames))

def _input_code(line, comments, quote = "", escapes = False, triple = False):
    # Keep a placeholder for each quoted argument and hide its delimiters.
    if not quote and "'" not in line and '"' not in line and (not escapes or "\\" not in line):
        for mark in comments.elems():
            line = line.split(mark, 1)[0]
        return line, quote
    code = []
    escaped = False
    skip = 0
    chars = list(line.elems())
    for index, char in enumerate(chars):
        if skip:
            skip -= 1
            continue
        if escaped:
            escaped = False
        elif escapes and char == "\\":
            escaped = True
            if not quote:
                code.append("~")
        elif triple and char == '"' and quote in ("", '"""') and chars[index:index + 3] == ['"', '"', '"']:
            skip = 2
            if quote:
                quote = ""
            else:
                quote = '"""'
                code.append("~")
        elif quote:
            if char == quote:
                quote = ""
        elif char in comments:
            break
        elif char in ("'", '"'):
            quote = char
            code.append("~")
        else:
            code.append(char)
    return "".join(code), quote

def _literal_rule(value, rule, number_parser):
    if rule.endswith("-int"):
        number = _integer(value)
        return number != None and number >= (1 if rule == "positive-int" else 0)
    number = number_parser(value)
    return number != None and (rule != "positive" or number > 0) and (rule != "nonnegative" or number >= 0)

def _input_usage(report, line, usage):
    _diagnostic(report, "Error", line, _tr("Use {}", "请使用 {}。").format(usage))

def _viewer_error(report, position, english, chinese, width = 1):
    line, column = position
    _diagnostic(report, "Error", line, _tr(english, chinese), (column, column + width))

def _viewer_statement(report, source, position, pml):
    words = source.split(None, 1)
    if not words:
        return None
    name = words[0]
    arguments = words[1].strip() if len(words) == 2 else ""
    if pml and name in ("python", "skip", "embed"):
        sentinel = name + " end"
        # embed accepts key and format before its optional sentinel.
        for index, argument in enumerate(arguments.split(",")):
            key, equals, value = argument.partition("=")
            if key.strip() == "sentinel" and equals:
                sentinel = value.strip() or sentinel
                break
            if index == (2 if name == "embed" else 0) and not equals and argument.strip():
                sentinel = argument.strip()
        return (sentinel, position)
    usage = _PML_FILE_COMMANDS if pml else _CXC_FILE_COMMANDS
    if name in usage and (not arguments or (pml and arguments.startswith(","))):
        _viewer_error(report, position, "Use " + usage[name] + ".", "请使用 " + usage[name] + "。", len(name))
    return None

def _viewer_commands(report, rows, pml):
    parts = []
    start = None
    quote = None
    groups = []
    for number, row in rows:
        if not start and not any([char in row for char in (";", '"', "'", "(", ")", "[", "]", "{", "}", "#")]):
            code = row.lstrip()
            if code and not (pml and code.startswith("/")):
                column = 1
                for char in row.elems():
                    if char.strip():
                        break
                    column += 1
                start = (number, column)
                parts.append(code)
            continue
        chars = list(row.elems())
        segment = 0
        escaped = False
        for index, char in enumerate(chars):
            position = (number, index + 1)
            if not start:
                if not char.strip():
                    segment = index + 1
                    continue
                if char == "#" or (pml and char == "/"):
                    segment = len(chars)
                    break
                start = position
            if escaped:
                escaped = False
            elif quote:
                if char == "\\":
                    escaped = True
                elif char == quote[0]:
                    quote = None
            elif char in ('"', "'") and (index == segment or chars[index - 1] in " \t,=([{"):
                quote = (char, position)
            elif pml and char in "([{":
                groups.append((char, position))
            elif pml and char in _PML_OPEN_DELIMITER:
                if not groups or groups[-1][0] != _PML_OPEN_DELIMITER[char]:
                    _viewer_error(report, position, "Check this closing delimiter.", "请核对这个闭合括号。")
                else:
                    groups.pop()
            elif char == ";" and not groups:
                parts.append("".join(chars[segment:index]))
                block = _viewer_statement(report, " ".join(parts), start, pml)
                if block:
                    return block
                parts = []
                start = None
                segment = index + 1
        if segment < len(chars):
            parts.append("".join(chars[segment:]))
    if quote:
        _viewer_error(report, quote[1], "Close the quoted argument.", "请闭合这个参数的引号。")
    elif groups:
        _viewer_error(report, groups[-1][1], "Close this opening delimiter.", "请闭合这个括号。")
    elif start:
        return _viewer_statement(report, " ".join(parts), start, pml)
    return None

def _check_viewer(pml):
    report = _report()
    block = None
    rows = []
    lines = text().split("\n")
    if not lines[-1]:
        lines.pop()
    for number, line in enumerate(lines, 1):
        if block:
            if line.strip() == block[0]:
                block = None
            continue
        row = line.rstrip()
        if not rows and (not row or row.lstrip().startswith("#")):
            continue
        if pml and row.endswith("\\"):
            rows.append((number, row[:-1]))
            continue
        rows.append((number, row))
        block = _viewer_commands(report, rows, pml)
        rows = []
    if block:
        sentinel, position = block
        message = _tr("End this block with {}.", "请用 {} 结束这个块。").format(sentinel)
        _diagnostic(report, "Error", position[0], message)
    if rows:
        _diagnostic(report, "Error", rows[-1][0], _tr("Finish the continued PyMOL command.", "请补齐 PyMOL 的续行命令。"))
    _finish(report, "PyMOL PML" if pml else "ChimeraX CXC")

def pml_check():
    """Check PyMOL commands, quoted arguments, continuations and embedded block boundaries."""
    _check_viewer(True)

def cxc_check():
    """Check ChimeraX commands and quoted arguments while preserving model selectors."""
    _check_viewer(False)

def lammps_check():
    """Check LAMMPS inputs for command continuations, quotes, and common literal arguments."""
    report = _report()
    commands = 0
    start = 0
    code = ""
    quote = ""
    comment = False
    lines = text().split("\n")
    if not lines[-1]:
        lines.pop()
    for number, line in enumerate(lines, 1):
        trailing = line.rstrip()
        continues = trailing.endswith("&")
        if comment or (not start and line.lstrip().startswith("#")):
            comment = continues
            continue
        part, quote = _input_code(trailing[:-1] if continues else line, "#", quote, triple = True)
        if not part.strip() and not start:
            continue
        start = start or number
        code += part
        if continues or quote == '"""':
            continue
        word = code.split()
        if quote:
            _diagnostic(report, "Error", start, _tr("Close the quoted LAMMPS argument.", "请闭合 LAMMPS 参数的引号。"))
        elif word:
            commands += 1
            name = word[0]
            literal = len(word) < 2 or ("$" not in word[1] and "~" not in word[1])
            if literal and name in ("units", "dimension", "timestep", "run"):
                value = word[1] if len(word) > 1 else ""
                if name == "units" and (len(word) != 2 or value not in _LAMMPS_UNITS):
                    _input_usage(report, start, "units " + "|".join(_LAMMPS_UNITS))
                elif name == "dimension" and (len(word) != 2 or value not in ("2", "3")):
                    _input_usage(report, start, "dimension 2|3")
                elif name == "timestep" and (len(word) != 2 or not _literal_rule(value, "positive", parse_number)):
                    _input_usage(report, start, "timestep <positive number>")
                elif name == "run" and not _literal_rule(value, "nonnegative-int", parse_number):
                    _input_usage(report, start, "run <nonnegative integer> [options]")
        start = 0
        code = ""
        quote = ""
    if start:
        _diagnostic(report, "Error", start, _tr("Finish the continued LAMMPS command.", "请补齐 LAMMPS 的续行命令。"))
    if not commands and not report["Error"]:
        _diagnostic(report, "Error", 0, _tr("No LAMMPS commands found.", "未找到 LAMMPS 命令。"))
    _finish(report, _tr("LAMMPS | Commands: {}", "LAMMPS | 命令数：{}").format(commands))

def cp2k_check():
    """Check CP2K input section nesting, named endings and local preprocessor directives."""
    report = _report()
    sections = []
    conditions = []
    count = 0
    includes = False
    conditional = False
    source = text()
    for number, line in enumerate(source.split("\n"), 1):
        code, unused = _input_code(line, "#!")
        word = code.split()
        if not word:
            continue
        token = word[0].upper()
        if token.startswith("@"):
            if token == "@IF":
                conditional = True
                conditions.append(number)
                if len(word) == 1:
                    _input_usage(report, number, "@IF <condition>")
            elif token == "@ENDIF":
                if conditions:
                    conditions.pop()
                else:
                    _diagnostic(report, "Error", number, _tr("@ENDIF needs a preceding @IF.", "@ENDIF 缺少对应的 @IF。"))
                if len(word) > 1:
                    _input_usage(report, number, "@ENDIF")
            elif token == "@INCLUDE":
                includes = True
                if len(word) != 2:
                    _input_usage(report, number, "@INCLUDE <file>")
            elif token == "@SET" and len(word) < 3:
                _input_usage(report, number, "@SET <variable> <value>")
            continue
        if conditions or not token.startswith("&"):
            continue
        if token == "&END":
            if len(word) > 2:
                _input_usage(report, number, "&END [section]")
            if not sections:
                _diagnostic(report, "Warning", number, _tr("No opening section in this file. Verify the parent input or add the matching section.", "本文件缺少对应的起始段。请核对父输入文件或补齐起始段。"))
                continue
            name, opened = sections.pop()
            if len(word) > 1 and word[1].upper() != name and "$" not in word[1] and "$" not in name:
                level = "Warning" if includes or conditional else "Error"
                _diagnostic(report, level, number, _tr("Use &END {} to close the section opened on line {}.", "请使用 &END {} 结束第 {} 行开启的段。").format(name, opened))
        elif token == "&":
            _input_usage(report, number, "&<section>")
        else:
            sections.append((token[1:], number))
            count += 1
    for opened in conditions:
        _diagnostic(report, "Error", opened, _tr("Add the matching @ENDIF.", "请补齐对应的 @ENDIF。"))
    for name, opened in sections:
        level = "Warning" if includes or conditional else "Error"
        _diagnostic(report, level, opened, _tr("Add &END {} to close this section.", "请添加 &END {} 以结束此段。").format(name))
    if not source.strip():
        _diagnostic(report, "Error", 0, _tr("No CP2K input found.", "未找到 CP2K 输入内容。"))
    _finish(report, _tr("CP2K | Sections: {}", "CP2K | 段数：{}").format(count))

def namd_check():
    """Check common literal settings and run/minimize arguments in a NAMD configuration."""
    report = _report()
    checked = 0
    depth = 0
    continued = False
    quote = ""
    for number, line in enumerate(text().split("\n"), 1):
        line = line.strip()
        if not line or (not quote and line.startswith("#")):
            continue
        simple = not (depth or continued or quote)
        code, quote = _input_code(line, "#", quote, escapes = True)
        continued = line.endswith("\\")
        depth = max(0, depth + code.count("{") + code.count("[") - code.count("}") - code.count("]"))
        code = code.rstrip().rstrip(";")
        if not simple or continued or any([char in code for char in ("{", "}", "[", "]", ";", "$", "~")]):
            continue
        word = code.replace("=", " = ").split()
        if not word:
            continue
        name = word[0].lower()
        if name in ("run", "minimize", "numsteps", "timestep", "temperature"):
            checked += 1
            args = word[1:]
            if args[:1] == ["="] and name not in ("run", "minimize"):
                args = args[1:]
            if name == "run" and args[:1] == ["norepeat"]:
                args = args[1:]
            if name in ("run", "minimize", "numsteps"):
                rule, usage = "nonnegative-int", name + (" [norepeat]" if name == "run" else "") + " <steps>"
            elif name == "timestep":
                rule, usage = "positive", "timestep <positive fs>"
            else:
                rule, usage = "nonnegative", "temperature <nonnegative K>"
            if len(args) != 1 or not _literal_rule(args[0], rule, parse_number):
                _input_usage(report, number, usage)
    _finish(report, _tr("NAMD | Literal settings checked: {}", "NAMD | 已检查字面参数数：{}").format(checked))

def _namelist_input(report, source, dialect):
    group = ""
    opened = 0
    quote = ""
    count = 0
    settings = {}
    outside = []
    qe = dialect == "Quantum ESPRESSO"
    last_group = -1
    for number, line in enumerate(source.split("\n"), 1):
        code, quote = _input_code(line, "!", quote)
        words = code.replace("/", " / ").replace(",", " , ").replace("=", " = ").split()
        # Outside namelists, AMBER allows titles and group masks and pw.x has cards.
        if not group and (not words or words[0][:1] not in ("&", "$")):
            quote = ""
            if words and qe and not code.lstrip().startswith("#"):
                outside.append((number, code))
            continue
        for index, word in enumerate(words):
            lower = word.lower()
            name = lower[1:]
            if lower in ("/", "&end", "$end"):
                if group:
                    group = ""
            elif lower[:1] in ("&", "$") and name and not name.strip(_KEY_CHARS):
                if group:
                    _diagnostic(report, "Error", opened, _tr("Terminate &{} with / before the next namelist.", "请在下一段前用 / 结束 &{}。").format(group.upper()))
                group = name
                opened = number
                count += 1
                order = _QE_GROUP_ORDER.get(name) if qe else None
                if order != None:
                    if order <= last_group:
                        _diagnostic(report, "Error", number, _tr("Check namelist order and duplicates: &CONTROL, &SYSTEM, &ELECTRONS, &IONS, &CELL.", "请核对 namelist 是否重复，并按 &CONTROL、&SYSTEM、&ELECTRONS、&IONS、&CELL 的顺序排列。"))
                    last_group = max(order, last_group)
            elif group and index + 1 < len(words) and words[index + 1] == "=":
                rules = _NAMELIST_NUMBERS.get(group, {})
                rule = rules.get(lower)
                if rule and (dialect, group) in (("AMBER", "cntrl"), ("Quantum ESPRESSO", "system")):
                    value = words[index + 2] if index + 2 < len(words) else ""
                    if not value:
                        # Fortran permits an assignment value on the following line.
                        continue
                    if not _literal_rule(value, rule, _fortran_number):
                        _diagnostic(report, "Error", number, _tr("Check the numeric value or supply a number for {}.", "请检查 {} 的数值或补上数值。").format(lower))
                    elif rule.endswith("-int"):
                        settings[lower] = _integer(value)
    if group:
        _diagnostic(report, "Error", opened, _tr("Terminate &{} with / and close any quoted values.", "请闭合引号，并用 / 结束 &{}。").format(group.upper()))
    if not count:
        _diagnostic(report, "Error", 0, _tr("No Fortran namelist found. Start with &{}.", "未找到 Fortran namelist。请使用 &{} 开始。").format("CNTRL" if dialect == "AMBER" else "CONTROL"))
    return count, settings, outside

def mdin_check():
    """Check AMBER MDIN namelists and common control values. Accepts group masks after the namelists."""
    report = _report()
    count, unused_settings, unused_rows = _namelist_input(report, text(), "AMBER")
    _finish(report, _tr("AMBER MDIN | Namelists: {}", "AMBER MDIN | Namelist 数：{}").format(count))

def _qe_check_card(report, card, header, mode, rows, settings):
    size = {"ATOMIC_SPECIES": settings.get("ntyp"), "CELL_PARAMETERS": 3}.get(card)
    if card == "ATOMIC_POSITIONS" and mode != "crystal_sg":
        size = settings.get("nat")
    if size != None and len(rows) < size:
        _diagnostic(report, "Error", header, _tr("{} has {} rows. Supply {}.", "{} 有 {} 行，应提供 {} 行。").format(card, len(rows), size))
    if card == "CELL_PARAMETERS":
        for number, words in rows[:3]:
            if len(words) != 3 or any([_fortran_number(word) == None for word in words]):
                _input_usage(report, number, "CELL_PARAMETERS: <x> <y> <z>")
    if card == "ATOMIC_SPECIES" and size != None:
        for number, words in rows[:size]:
            if len(words) != 3 or _fortran_number(words[1]) == None:
                _input_usage(report, number, "ATOMIC_SPECIES: <label> <mass> <pseudopotential>")
    if card == "ATOMIC_POSITIONS" and size != None:
        for number, words in rows[:size]:
            if len(words) not in (4, 7) or any([_integer(word) not in (0, 1) for word in words[4:]]):
                _input_usage(report, number, "ATOMIC_POSITIONS: <label> <x> <y> <z> [<0|1> <0|1> <0|1>]")
    if card in ("K_POINTS", "ADDITIONAL_K_POINTS"):
        valid_modes = _QE_K_POINTS if card == "K_POINTS" else [item for item in _QE_K_POINTS if item not in ("gamma", "automatic")]
        if mode not in valid_modes:
            _input_usage(report, header, card + " {" + "|".join(valid_modes) + "}")
        elif mode == "automatic":
            if not rows:
                _diagnostic(report, "Error", header, _tr("Add the grid dimensions and offsets after K_POINTS automatic.", "请在 K_POINTS automatic 下一行补上网格和偏移量。"))
            else:
                number, words = rows[0]
                if len(words) != 6 or any([not _literal_rule(word, "positive-int", _fortran_number) for word in words[:3]]) or any([_integer(word) not in (0, 1) for word in words[3:]]):
                    _input_usage(report, number, "K_POINTS automatic: <n1> <n2> <n3> <0|1> <0|1> <0|1>")
        elif mode != "gamma":
            if not rows or len(rows[0][1]) != 1 or not _literal_rule(rows[0][1][0], "positive-int", _fortran_number):
                _diagnostic(report, "Error", rows[0][0] if rows else header, _tr("Provide the number of k-points before the list.", "请先写明 k 点数量，再列出各点。"))
            elif len(rows) - 1 < _integer(rows[0][1][0]):
                _diagnostic(report, "Error", rows[0][0], _tr("The k-point list has fewer rows than declared.", "k 点列表的实际行数少于声明数量。"))
            else:
                for number, words in rows[1:1 + _integer(rows[0][1][0])]:
                    if len(words) != 4 or any([_fortran_number(word) == None for word in words]):
                        _input_usage(report, number, card + ": <kx> <ky> <kz> <weight or segment count>")

def qe_check():
    """Check Quantum ESPRESSO pw.x namelists, species counts, cell vectors and k-point cards."""
    report = _report()
    count, settings, outside = _namelist_input(report, text(), "Quantum ESPRESSO")
    card = ""
    rows = []
    header = 0
    mode = ""
    for number, code in outside:
        word = code.split()
        name = word[0].upper()
        if name in _QE_CARDS:
            if card:
                _qe_check_card(report, card, header, mode, rows, settings)
            card, header, rows = name, number, []
            mode = code.lstrip()[len(word[0]):].strip().strip("({})").strip().lower() or "tpiba"
        elif card:
            rows.append((number, word))
    if card:
        _qe_check_card(report, card, header, mode, rows, settings)
    _finish(report, _tr("Quantum ESPRESSO | Namelists: {}", "Quantum ESPRESSO | Namelist 数：{}").format(count))

def _pdb_check_atom(report, number, line):
    if line[:6] not in ("ATOM  ", "HETATM") or len(line) < 54 or line[:66].strip(_PDB_ASCII):
        _diagnostic(report, "Error", number, _tr("Expected fixed-width ASCII ATOM/HETATM columns through column 54", "ATOM/HETATM 记录的前 54 列应为定宽 ASCII 字段。"))
        return
    if not line[12:16].strip():
        _diagnostic(report, "Error", number, _tr("Missing atom name (columns 13–16)", "缺少原子名（第 13–16 列）。"), (13, 17))
    if not line[17:20].strip():
        _diagnostic(report, "Error", number, _tr("Missing residue name (columns 18–20)", "缺少残基名（第 18–20 列）。"), (18, 21))
    if _integer(line[6:11].strip()) == None:
        _diagnostic(report, "Error", number, _tr("Invalid atom serial (columns 7–11)", "原子序号无效（第 7–11 列）。"), (7, 12))
    if _integer(line[22:26].strip()) == None:
        _diagnostic(report, "Error", number, _tr("Invalid residue sequence number (columns 23–26)", "残基序号无效（第 23–26 列）。"), (23, 27))
    for start, label in [(30, "X"), (38, "Y"), (46, "Z")]:
        if parse_number(line[start:start + 8]) == None:
            message = _tr("Invalid {} coordinate (columns {}–{})", "{} 坐标无效（第 {}–{} 列）。").format(label, start + 1, start + 8)
            _diagnostic(report, "Error", number, message, (start + 1, start + 9))
    for start, label in [(54, _tr("occupancy", "占有率")), (60, _tr("temperature factor", "温度因子"))]:
        field = line[start:start + 6]
        if field.strip() and (len(field) != 6 or parse_number(field) == None):
            message = _tr("Invalid {} (columns {}–{})", "{}无效（第 {}–{} 列）。").format(label, start + 1, start + 6)
            _diagnostic(report, "Error", number, message, (start + 1, start + len(field) + 1))

def _pdb_site(residue, model):
    name, chain, number = residue[:3]
    position = _tr("{} {} chain {}", "{} {}，链 {}").format(name, number.strip(), chain.strip() or _tr("(blank)", "（空）"))
    return _tr("{} model {}", "{}，模型 {}").format(position, model) if model else position

def _pdb_check_segment(report, residues, modified, model, ter, counts):
    peptide = []
    named_ends = {}
    for index, residue in enumerate(residues):
        name, chain, number, line, backbone, _ = residue
        parent = modified.get((name, chain, number)) or _PDB_NONSTANDARD.get(name)
        if parent in _PDB_AMINO_ACIDS or name in _PDB_NONSTANDARD:
            peptide.append(index)
            counts["nonstandard"] += 1
            parent_hint = _tr(" (parent {})", "（母体残基 {}）").format(parent) if parent else ""
            _note(report, line, _tr("{} is a nonstandard amino acid{}. Use a matching residue template and parameters. If restoring the parent, rebuild and verify the atom names and connectivity as well as the residue name.", "{} 是非标准氨基酸{}。请使用匹配的残基模板和参数。若需恢复为母体残基，请重建并核对原子、键连和残基名称。").format(_pdb_site(residue, model), parent_hint))
        elif name in _PDB_AMINO_ACIDS:
            peptide.append(index)
            counts["standard"] += 1
        elif name in _PDB_VARIANTS:
            peptide.append(index)
            counts["variants"] += 1
            _note(report, line, _tr("{} is a variant of {}. Verify the intended protonation or bonding and use the matching force-field template.", "{} 是 {} 的变体。请核对预期的质子化状态或键连，并使用匹配的力场模板。").format(_pdb_site(residue, model), _PDB_VARIANTS[name]))
        elif len(name) == 4 and name[0] in ("N", "C") and name[1:] in _PDB_AMINO_ACIDS:
            peptide.append(index)
            counts["variants"] += 1
            named_ends[index] = name[0]
            _note(report, line, _tr("{} has a force-field-specific terminal name. Verify that the selected force field expects it and preserve the coordinate columns.", "{} 使用了特定力场的末端命名。请核对该力场的模板并保持坐标列对齐。").format(_pdb_site(residue, model)))
        elif len(backbone) == len(_PDB_BACKBONE) and name not in _PDB_CAPS:
            peptide.append(index)
            counts["unrecognized"] += 1
            _note(report, line, _tr("{} has a peptide-like backbone and an unrecognized residue name. Check the source structure and MODRES. For a confirmed naming error, use the three-letter code in columns 18–20 on every atom of the residue and match the template's atom names.", "{} 有肽样主链，但残基名称无法识别。请核对原始结构和 MODRES。若确认是命名错误，请在该残基所有原子记录的第 18–20 列使用正确的三字母代码，并核对模板中的原子名。").format(_pdb_site(residue, model)))
    if not peptide:
        return

    first, last = peptide[0], peptide[-1]
    peptide_sites = {tuple(residues[index][1:3]): True for index in peptide}
    first_site, last_site = tuple(residues[first][1:3]), tuple(residues[last][1:3])
    n_cap = first > 0 and _PDB_CAPS.get(residues[first - 1][0]) == "N"
    c_cap = last + 1 < len(residues) and _PDB_CAPS.get(residues[last + 1][0]) == "C"
    for index, residue in enumerate(residues):
        name, chain, number, line, _, oxt_line = residue
        terminal = _PDB_CAPS.get(name)
        if terminal:
            if (n_cap and index == first - 1) or (c_cap and index == last + 1):
                _note(report, line, _tr("{} is a candidate {}-terminal cap. Verify its bond and atom names against the selected force field.", "{} 是候选 {} 端封端基团。请根据选用的力场核对键连和原子名。").format(_pdb_site(residue, model), terminal))
            elif first - 1 <= index and index <= last + 1:
                _diagnostic(report, "Warning", line, _tr("{} is out of position for a {}-terminal cap. Check chain boundaries and cap connectivity.", "{} 不在预期的 {} 端封端位置，请核对链边界和封端键连。").format(_pdb_site(residue, model), terminal))
        site = (chain, number)
        named_end = named_ends.get(index)
        if (named_end == "N" and site != first_site) or (named_end == "C" and site != last_site):
            _diagnostic(report, "Warning", line, _tr("{} has a {}-terminal name away from that end. Check chain boundaries and the force-field residue name.", "{} 用了 {} 端残基名，但位置不在该端。请核对链边界和力场的残基命名。").format(_pdb_site(residue, model), named_end))
        if oxt_line and site in peptide_sites:
            if site != last_site:
                _diagnostic(report, "Warning", oxt_line, _tr("OXT on {} precedes a later peptide residue. Check the chain boundary before changing atom names.", "{} 上的 OXT 后面还有肽残基。请先核对链边界，再修改原子名。").format(_pdb_site(residue, model)))
            elif c_cap:
                _diagnostic(report, "Warning", oxt_line, _tr("OXT on {} occurs next to a C-terminal cap. Verify the intended terminal chemistry and template.", "{} 上的 OXT 紧邻 C 端封端基团，请核对预期的末端结构和模板。").format(_pdb_site(residue, model)))

    if ter:
        identity, line = ter
        end = last + 1 if c_cap else last
        if end == len(residues) - 1 and identity[0] and identity != tuple(residues[end][:3]):
            _diagnostic(report, "Warning", line, _tr("TER does not match {}. Use the final residue name, chain, sequence number and insertion code.", "TER 与 {} 不一致。请使用链末残基的名称、链 ID、序号和插入码。").format(_pdb_site(residues[end], model)))
    if not n_cap or not c_cap:
        ends = []
        if not n_cap:
            ends.append(_tr("N-end {}", "N 端 {}").format(_pdb_site(residues[first], model)))
        if not c_cap:
            has_oxt = residues[last][5]
            ends.append(_tr("C-end {} ({})", "C 端 {}（{}）").format(_pdb_site(residues[last], model), _tr("OXT present", "有 OXT") if has_oxt else _tr("no OXT in coordinates", "坐标中没有 OXT")))
        _note(report, residues[first][3], _tr("{}. Verify chain breaks and select the terminal template for the intended chemistry and force field.", "{}。请核对链断点，并按预期的末端结构和力场选择模板。").format(", ".join(ends)))

def pdb_check():
    """Check PDB columns, standard and modified amino acids, and peptide termini in the active document."""
    report = _report()
    atoms = 0
    models = 0
    open_model = 0
    model_serial = ""
    found_end = False
    unmodeled_atom = 0
    modified = {}
    segments = []
    residues = []
    for index, line in enumerate(text().split("\n")):
        number = index + 1
        record = line[:6].strip()
        if record in ("ATOM", "HETATM"):
            atoms += 1
            if not open_model and not unmodeled_atom:
                unmodeled_atom = number
            _pdb_check_atom(report, number, line)
            if len(line) >= 27 and not line[:27].strip(_PDB_ASCII) and line[17:21].strip() and line[22:26].strip():
                chain = line[21:22]
                if residues and residues[-1][1] != chain:
                    segments.append((residues, model_serial, None))
                    residues = []
                name, position = line[17:21].strip(), line[22:27]
                if not residues or residues[-1][:3] != [name, chain, position]:
                    residues.append([name, chain, position, number, {}, 0])
                atom = line[12:16].strip()
                if atom == "OXT":
                    residues[-1][5] = number
                elif record == "ATOM" and atom in _PDB_BACKBONE:
                    residues[-1][4][atom] = True
        elif record == "MODRES" and len(line) >= 27:
            modified[(line[12:15].strip(), line[16:17], line[18:23])] = line[24:27].strip()
        elif record == "TER" and residues:
            identity = (line[17:21].strip(), line[21:22], line[22:27])
            segments.append((residues, model_serial, (identity, number)))
            residues = []
        elif record == "MODEL":
            if residues:
                segments.append((residues, model_serial, None))
                residues = []
            if open_model:
                _diagnostic(report, "Error", number, _tr("MODEL before closing MODEL on line {}", "第 {} 行的 MODEL 尚未结束，又遇到了新的 MODEL。").format(open_model))
            open_model = number
            models += 1
            model_serial = line[10:14].strip()
            if _integer(model_serial) == None:
                model_serial = ""
                end = len(line) + 1
                _diagnostic(report, "Error", number, _tr("Invalid MODEL serial (columns 11–14)", "MODEL 序号无效（第 11–14 列）。"), (min(11, end), min(15, end)))
        elif record == "ENDMDL":
            if residues:
                segments.append((residues, model_serial, None))
                residues = []
            if not open_model:
                _diagnostic(report, "Error", number, _tr("ENDMDL without MODEL", "ENDMDL 没有对应的 MODEL。"))
            open_model = 0
            model_serial = ""
        elif record == "END":
            found_end = True
    if not atoms:
        _diagnostic(report, "Error", 0, _tr("No ATOM or HETATM records found", "未找到 ATOM 或 HETATM 记录。"))
    if open_model:
        _diagnostic(report, "Error", open_model, _tr("MODEL has no matching ENDMDL", "MODEL 缺少对应的 ENDMDL。"))
    if models and unmodeled_atom:
        _diagnostic(report, "Error", unmodeled_atom, _tr("ATOM/HETATM record outside a MODEL block", "ATOM/HETATM 记录位于 MODEL 块之外。"))
    if atoms and not found_end:
        _diagnostic(report, "Warning", 0, _tr("Missing END record", "缺少 END 记录。"))
    if residues:
        segments.append((residues, model_serial, None))
    counts = {"standard": 0, "nonstandard": 0, "variants": 0, "unrecognized": 0}
    for residues, model, ter in segments:
        _pdb_check_segment(report, residues, modified, model, ter, counts)
    _finish(report, _tr("PDB | Atom records: {} | MODEL records: {} | Standard amino acids: {} | Nonstandard amino acids: {} | Named variants: {} | Unrecognized peptide residues: {}", "PDB | 原子记录：{} | MODEL 记录：{} | 标准氨基酸：{} | 非标准氨基酸：{} | 已知变体：{} | 未识别的肽残基：{}").format(atoms, models, counts["standard"], counts["nonstandard"], counts["variants"], counts["unrecognized"]))

def _mdp_check_groups(report, seen):
    if "tc-grps" not in seen:
        return
    group_line, groups = seen["tc-grps"]
    expected = len(groups.split())
    for key in ("tau-t", "ref-t"):
        number, value = seen.get(key, (group_line, ""))
        count = len(value.split())
        if count != expected:
            _diagnostic(report, "Error", number, _tr("{} needs {} values for tc-grps, found {}", "{} 需要与 tc-grps 对应的 {} 个数值，实际有 {} 个。").format(key, expected, count))

def mdp_check():
    """Check GROMACS MDP assignments, common parameter values and temperature coupling groups. Empty values use defaults where available."""
    report = _report()
    seen = {}
    assignments = 0
    for index, raw in enumerate(text().split("\n")):
        line = raw.split(";", 1)[0].strip()
        if not line:
            continue
        pair = line.split("=", 1)
        key = pair[0].strip().lower()
        number = index + 1
        if len(pair) != 2:
            _diagnostic(report, "Error", number, _tr("Expected a key = value assignment", "应使用 key = value 的参数赋值格式。"))
        elif not key or key.strip(_KEY_CHARS):
            _diagnostic(report, "Error", number, _tr("Invalid MDP parameter name", "MDP 参数名无效。"))
        else:
            assignments += 1
            key = key.replace("_", "-")
            value = pair[1].strip()
            if value:
                if key in seen:
                    _diagnostic(report, "Error", number, _tr("Duplicate parameter {} (first set on line {})", "参数 {} 重复，首次出现在第 {} 行。").format(key[:80], seen[key][0]))
                else:
                    seen[key] = (number, value)
                if key in _MDP_INTEGER_KEYS:
                    integer = _integer(value)
                    if integer == None:
                        _diagnostic(report, "Error", number, _tr("{} requires an integer", "{} 需要整数。").format(key))
                    elif key == "nsteps" and integer < -1:
                        _diagnostic(report, "Error", number, _tr("nsteps must be at least -1", "nsteps 必须大于或等于 -1。"))
                elif key in _MDP_REAL_KEYS and parse_number(value) == None:
                    _diagnostic(report, "Error", number, _tr("{} requires a finite number", "{} 需要有限数值。").format(key))
                elif key in ("tau-t", "ref-t") and None in [parse_number(item) for item in value.split()]:
                    _diagnostic(report, "Error", number, _tr("{} requires a list of finite numbers", "{} 需要一组有限数值。").format(key))
            if key in _MDP_TYPO_KEYS:
                _diagnostic(report, "Warning", number, _tr("Possible misspelling {}; use {}", "参数 {} 可能拼错，应为 {}。").format(key, _MDP_TYPO_KEYS[key]))
    integrator = seen.get("integrator", (0, "md"))[1].lower().replace("_", "-")
    if "dt" in seen and integrator in _MDP_DYNAMICS:
        number, value = seen["dt"]
        timestep = parse_number(value)
        if timestep != None and timestep <= 0:
            _diagnostic(report, "Error", number, _tr("dt must be positive for {}", "使用 {} 积分器时，dt 必须为正数。").format(integrator))
    _mdp_check_groups(report, seen)
    if not assignments:
        _diagnostic(report, "Error", 0, _tr("No MDP assignments found", "未找到 MDP 参数赋值。"))
    _finish(report, _tr("MDP | Assignments: {}", "MDP | 赋值项：{}").format(assignments))

def _packmol_restraint(report, line, key, values):
    if key == "fixed":
        if len(values) != 6 or None in [_fortran_number(value) for value in values]:
            _diagnostic(report, "Error", line, _tr("fixed requires six numbers", "fixed 需要六个数值。"))
        return
    if not values:
        _diagnostic(report, "Error", line, _tr("Expected a shape after {}", "{} 后需要指定形状。").format(key))
        return
    shape = values[0].lower()
    shapes = _PACKMOL_VOLUMES if key in ("inside", "outside") else _PACKMOL_SURFACES
    count = shapes.get(shape)
    coordinates = [_fortran_number(value) for value in values[1:]]
    if count == None:
        _diagnostic(report, "Error", line, _tr("Invalid shape for {}: {}", "{} 的形状无效：{}。").format(key, shape[:80]))
    elif len(coordinates) != count or None in coordinates:
        _diagnostic(report, "Error", line, _tr("{} {} requires {} numbers", "{} {} 需要 {} 个数值。").format(key, shape, count))
    elif shape == "box" and any([upper < lower for lower, upper in zip(coordinates[:3], coordinates[3:])]):
        _diagnostic(report, "Error", line, _tr("Box maxima must be at least the minima", "盒子上限必须大于或等于下限。"))
    elif shape in ("cube", "sphere") and coordinates[3] <= 0:
        _diagnostic(report, "Error", line, _tr("{} requires a positive size", "{} 的尺寸必须为正数。").format(shape))

def packmol_check():
    """Check Packmol file types, directives, structure and atoms blocks, and common restraints."""
    report = _report()
    structure = 0
    atoms = 0
    structures = 0
    molecule_count = 0
    global_directives = {}
    for index, raw in enumerate(text().split("\n")):
        words = raw.split("#", 1)[0].split()
        if not words:
            continue
        number = index + 1
        key = words[0].lower()
        values = words[1:]
        if key == "structure":
            structures += 1
            if structure:
                _diagnostic(report, "Error", number, _tr("Nested structure block", "structure 块不能嵌套。"))
                continue
            structure = number
            if not values:
                _diagnostic(report, "Error", number, _tr("Expected a coordinate file after structure", "structure 后需要指定坐标文件。"))
        elif key == "atoms":
            if not structure or atoms:
                _diagnostic(report, "Error", number, _tr("atoms must open inside a structure without an open atoms block", "atoms 必须位于 structure 块内，且不能嵌套在另一个 atoms 块内。"))
                continue
            atoms = number
            indices = [_integer(value) for value in values]
            if not indices or any([index == None or index <= 0 for index in indices]):
                _diagnostic(report, "Error", number, _tr("Expected positive atom indices after atoms", "atoms 后需要正整数原子编号。"))
        elif key == "end":
            block = values[0].lower() if len(values) == 1 else ""
            if atoms and (block == "atoms" or not values):
                atoms = 0
            elif block == "structure" and structure:
                if atoms:
                    _diagnostic(report, "Error", atoms, _tr("atoms block has no matching end atoms", "atoms 块缺少对应的 end atoms。"))
                    atoms = 0
                if not molecule_count:
                    _diagnostic(report, "Warning", structure, _tr("Missing number directive; Packmol assumes one molecule", "缺少 number 指令，Packmol 将采用一个分子。"))
                structure = 0
                molecule_count = 0
            else:
                _diagnostic(report, "Error", number, _tr("Unmatched or malformed end directive", "end 指令格式错误或没有匹配的起始指令。"))
        elif key in ("tolerance", "output", "filetype", "seed", "pbc", "check"):
            if structure:
                _diagnostic(report, "Error", number, _tr("{} belongs outside structure blocks", "{} 应写在 structure 块之外。").format(key))
            elif key in global_directives:
                _diagnostic(report, "Warning", number, _tr("Duplicate {} directive (line {})", "{} 指令重复，首次出现在第 {} 行。").format(key, global_directives[key]))
            else:
                global_directives[key] = number
            if key == "tolerance":
                tolerance = _fortran_number(values[0]) if len(values) == 1 else None
                if tolerance == None or tolerance <= 0:
                    _diagnostic(report, "Error", number, _tr("Expected a positive tolerance", "tolerance 必须为正数。"))
            elif key == "output" and not values:
                _diagnostic(report, "Error", number, _tr("Expected an output file", "需要指定输出文件。"))
            elif key == "filetype" and (len(values) != 1 or values[0].lower() not in _PACKMOL_FILETYPES):
                _diagnostic(report, "Error", number, _tr("filetype must be one of: {}", "filetype 必须是以下格式之一：{}。").format(", ".join(_PACKMOL_FILETYPES)))
            elif key == "seed" and (len(values) != 1 or _integer(values[0]) == None):
                _diagnostic(report, "Error", number, _tr("seed requires an integer", "seed 需要整数。"))
            elif key == "check" and values:
                _diagnostic(report, "Error", number, _tr("check takes no arguments", "check 不接收参数。"))
            elif key == "pbc":
                limits = [_fortran_number(value) for value in values]
                if len(limits) not in (3, 6) or None in limits:
                    _diagnostic(report, "Error", number, _tr("pbc requires three lengths or six box bounds", "pbc 需要三个长度或六个盒子边界值。"))
                elif any([upper <= lower for lower, upper in zip(limits[:3] if len(limits) == 6 else [0, 0, 0], limits[-3:])]):
                    _diagnostic(report, "Error", number, _tr("PBC box lengths must be positive in all directions", "PBC 盒子各方向的长度都必须为正数。"))
        elif key == "number":
            count = _integer(values[0]) if len(values) == 1 else None
            if not structure or atoms:
                _diagnostic(report, "Error", number, _tr("number belongs directly inside a structure block", "number 必须直接位于 structure 块内。"))
            elif molecule_count:
                _diagnostic(report, "Error", number, _tr("Duplicate number in structure (line {})", "structure 块内的 number 重复，首次出现在第 {} 行。").format(molecule_count))
            else:
                molecule_count = number
            if count == None or count <= 0:
                _diagnostic(report, "Error", number, _tr("Expected a positive integer after number", "number 后需要正整数。"))
        elif key in ("inside", "outside", "over", "above", "below", "fixed"):
            if not structure:
                _diagnostic(report, "Error", number, _tr("Restraint belongs inside a structure block", "约束应写在 structure 块内。"))
            _packmol_restraint(report, number, key, values)
        elif key not in _PACKMOL_OTHER_DIRECTIVES:
            suggestion = _PACKMOL_TYPO_DIRECTIVES.get(key)
            if suggestion:
                _diagnostic(report, "Error", number, _tr("Unrecognized Packmol directive {}; use {}", "无法识别 Packmol 指令 {}，应为 {}。").format(key, suggestion))
            else:
                _diagnostic(report, "Warning", number, _tr("Unrecognized Packmol directive {}; check spelling and version", "无法识别 Packmol 指令 {}，请核对拼写和 Packmol 版本。").format(key[:80]))
    if atoms:
        _diagnostic(report, "Error", atoms, _tr("atoms block has no matching end atoms", "atoms 块缺少对应的 end atoms。"))
    if structure:
        _diagnostic(report, "Error", structure, _tr("structure block has no matching end structure", "structure 块缺少对应的 end structure。"))
    if not structures:
        _diagnostic(report, "Error", 0, _tr("No structure blocks found", "未找到 structure 块。"))
    for key in ("tolerance", "output"):
        if key not in global_directives:
            _diagnostic(report, "Error", 0, _tr("Missing {} directive", "缺少 {} 指令。").format(key))
    _finish(report, _tr("Packmol | Structure blocks: {}", "Packmol | 结构块：{}").format(structures))

_GMX_PARAMETER_SECTIONS = ("defaults", "atomtypes", "bondtypes", "constrainttypes", "pairtypes",
                           "angletypes", "dihedraltypes", "nonbond_params", "cmaptypes",
                           "implicit_genborn_params", "implicit_surface_params")
_GMX_LINK_COLUMNS = {"bonds": 2, "pairs": 2, "pairs_nb": 2, "angles": 3, "dihedrals": 4,
                     "constraints": 2, "settles": 1, "position_restraints": 1, "cmap": 5,
                     "virtual_sites1": 2, "virtual_sites2": 3, "virtual_sites3": 4, "virtual_sites4": 5,
                     "distance_restraints": 2, "orientation_restraints": 2, "dihedral_restraints": 4,
                     "angle_restraints": 4, "angle_restraints_z": 2}
_GMX_IDENTIFIER_CHARS = _DIGITS + "abcdefghijklmnopqrstuvwxyz_"


def _gmx_identifier(value):
    return bool(value) and value[0] not in _DIGITS and not value.lower().strip(_GMX_IDENTIFIER_CHARS)


def _gmx_include(value):
    close = {"\"": "\"", "<": ">"}.get(value[:1])
    return close != None and value.find(close, 1) > 1


def _gmx_section_name(line):
    end = line.find("]")
    name = line[1:end].strip().lower().replace("-", "_") if end > 0 else ""
    if name in ("dummies1", "dummies2", "dummies3", "dummies4", "dummiesn"):
        return "virtual_sites" + name[-1]
    return name if not name.strip(_GMX_IDENTIFIER_CHARS) else ""


def _gmx_section_problem(section, sections, complete_topology):
    if section in _GMX_PARAMETER_SECTIONS and "moleculetype" in sections:
        return _tr("[ {} ] must precede [ moleculetype ]", "[ {} ] 必须在 [ moleculetype ] 之前。").format(section)
    if section == "molecules" and complete_topology and "system" not in sections:
        return _tr("[ molecules ] must follow [ system ]", "[ molecules ] 必须在 [ system ] 之后。")
    return None


def _gmx_link_problem(section, words, complete, atom_count):
    columns = _GMX_LINK_COLUMNS.get(section, len(words))
    if complete and len(words) < columns:
        return _tr("[ {} ] requires {} atom indices", "[ {} ] 需要 {} 个原子编号。").format(section, columns)
    indices = [_integer(word) for word in words[:columns]]
    if any([index == None or index < 1 for index in indices]):
        return _tr("[ {} ] requires positive integer atom indices", "[ {} ] 需要正整数原子编号。").format(section)
    if section == "settles" and indices:
        indices.append(indices[0] + 2)
    if atom_count != None:
        for index in indices:
            if index > atom_count:
                return _tr("[ {} ] atom index {} exceeds the molecule's {} atoms",
                           "[ {} ] 中的原子编号 {} 超过该分子的原子数 {}。").format(section, index, atom_count)
    if len(words) > columns or (complete and section == "cmap"):
        function = _integer(words[columns]) if len(words) > columns else None
        if (function == None or function < 1) and not (section == "virtual_sites3" and function in (-3, -4)):
            return _tr("Invalid function type in [ {} ]", "[ {} ] 的函数类型无效。").format(section)
    return None


_GMX_ATOM_NUMERIC_COLUMNS = (0, 2, 5, 6, 7, 9, 10)


def _gmx_atom_problem(words, complete):
    if complete and len(words) < 6:
        return _tr("Expected at least six fields in [ atoms ]", "[ atoms ] 至少需要六个字段。")
    if words:
        index = _integer(words[0])
        if index == None or index < 1:
            return _tr("Expected a positive atom index in [ atoms ]", "[ atoms ] 中需要正整数原子编号。")
    if len(words) > 2:
        residue = words[2]
        # GROMACS permits a single insertion code after the residue number.
        if _integer(residue) == None and (residue[-1:] in _DIGITS or _integer(residue[:-1]) == None):
            return _tr("Invalid residue number in [ atoms ]", "[ atoms ] 中的残基编号无效。")
    if len(words) > 5 and _integer(words[5]) == None:
        return _tr("Expected an integer charge group in [ atoms ]", "[ atoms ] 中需要整数电荷组。")
    for column in (6, 7, 9, 10):
        if column < len(words) and parse_number(words[column]) == None:
            return _tr("Expected a finite charge or mass in [ atoms ] (field {})", "[ atoms ] 的电荷或质量应为有限数值（第 {} 个字段）。").format(column + 1)
    if len(words) > 11:
        return _tr("Too many fields in [ atoms ]", "[ atoms ] 的字段过多。")
    return None


def _gmx_literal_prefix(section, words, macros):
    if section == "atoms":
        numeric_columns = _GMX_ATOM_NUMERIC_COLUMNS
    elif section in ("moleculetype", "molecules"):
        numeric_columns = (1,)
    else:
        numeric_columns = range(min(len(words), _GMX_LINK_COLUMNS.get(section, len(words)) + 1))
    for column, word in enumerate(words):
        # Unknown uppercase symbols in numeric fields may come from the MDP or
        # an include. Check the literal prefix even when the rest may expand.
        if word in macros or (column in numeric_columns and word.upper() == word and _gmx_identifier(word)):
            return words[:column], False
    return words, True


def _gmx_check(topology):
    report = _report()
    sections = {}
    branches = []
    macros = {}
    molecule_types = {}
    section = ""
    section_count = 0
    includes = 0
    has_conditions = False
    conditional_sections = {}
    populated = {}
    atom_count = None
    defaults_row = 0
    has_data = False
    deferred = False
    continuation = []
    first_line = 0
    lines = text().split("\n")
    if lines[-1] == "":
        lines.pop()
    for index, raw in enumerate(lines, 1):
        line = raw.strip()
        if line.startswith("#"):
            directive = line[1:].split(None, 1)
            key = directive[0] if directive else ""
            argument = directive[1] if len(directive) > 1 else ""
            value = argument.split(";", 1)[0].strip()
            if key in ("ifdef", "ifndef"):
                has_conditions = True
                if not branches and not _gmx_identifier(value):
                    _diagnostic(report, "Error", index, _tr("Expected one macro name after #{}", "#{} 后需要一个宏名。").format(key))
                branches.append((index, False))
            elif key in ("else", "endif"):
                if not branches:
                    _diagnostic(report, "Error", index, _tr("Unmatched #{}", "#{} 没有匹配的条件指令。").format(key))
                else:
                    opening, seen_else = branches.pop()
                    if key == "else":
                        if seen_else:
                            _diagnostic(report, "Error", index, _tr("Duplicate #else for line {}", "第 {} 行开始的条件块含重复的 #else。").format(opening))
                        branches.append((opening, True))
            elif key == "include":
                includes += 1
                section = ""
                atom_count = None
                continuation = []
                if not _gmx_include(argument) and not branches:
                    _diagnostic(report, "Error", index, _tr('Expected #include "file" or #include <file>', '应使用 #include "file" 或 #include <file>。'))
            elif key == "define":
                parts = value.split(None, 1)
                if parts:
                    macros[parts[0]] = True
                elif not branches:
                    _diagnostic(report, "Error", index, _tr("Expected a macro name after #define", "#define 后需要一个宏名。"))
            elif key == "undef":
                if not _gmx_identifier(value) and not branches:
                    _diagnostic(report, "Error", index, _tr("Expected one macro name after #undef", "#undef 后需要一个宏名。"))
                if not branches:
                    macros.pop(value, None)
            elif key and not branches:
                _diagnostic(report, "Error", index, _tr("Unknown preprocessor directive #{}", "未知的预处理指令 #{}。").format(key))
            continue
        if branches:
            if continuation and line:
                continuation = []
                section = ""
                atom_count = None
            # A branch can change the open section or insert atom rows.
            branch_line = line.split(";", 1)[0].strip()
            if branch_line.startswith("["):
                header = _gmx_section_name(branch_line)
                if header:
                    section_count += 1
                    conditional_sections[header] = True
                section = ""
                atom_count = None
            elif branch_line and section == "atoms":
                atom_count = None
            continue
        if line.endswith("\\") and ";" not in line:
            if not continuation:
                first_line = index
            continuation.append(line[:-1])
            continue
        if continuation:
            continuation.append(line)
            line = " ".join(continuation)
            continuation = []
            index = first_line
        line = line.split(";", 1)[0].strip()
        if not line:
            continue
        has_data = True
        if line in macros:
            deferred = True
            section = ""
            atom_count = None
            continue
        if line.startswith("["):
            section = _gmx_section_name(line)
            if not section:
                _diagnostic(report, "Error", index, _tr("Expected a section header such as [ atoms ]", "需要类似 [ atoms ] 的段标题。"))
                section = ""
                atom_count = None
                continue
            section_count += 1
            problem = _gmx_section_problem(section, sections, topology and not (includes or has_conditions or deferred))
            if problem:
                _diagnostic(report, "Error", index, problem)
            sections.setdefault(section, index)
            if section == "moleculetype":
                atom_count = 0
            elif section in ("system", "molecules", "intermolecular_interactions"):
                atom_count = None
            continue
        if not section and not includes and not has_conditions and not sections and topology:
            _diagnostic(report, "Error", index, _tr("Data appears before any section header", "数据行出现在第一个段标题之前。"))
        if section in ("system", "molecules"):
            populated[section] = True
        if section == "defaults":
            if defaults_row:
                _diagnostic(report, "Error", index, _tr("Second [ defaults ] record (first at line {})", "[ defaults ] 记录重复，首次出现在第 {} 行。").format(defaults_row))
            else:
                defaults_row = index
            continue
        if section not in _GMX_LINK_COLUMNS and section not in ("moleculetype", "molecules", "atoms", "exclusions"):
            continue
        words, complete = _gmx_literal_prefix(section, line.split(), macros)
        deferred = deferred or not complete
        if section == "atoms":
            problem = _gmx_atom_problem(words, complete)
            if problem == None and atom_count != None and words:
                atom_count += 1
                if _integer(words[0]) != atom_count:
                    problem = _tr("Expected atom index {}, found {}. Number atoms consecutively from 1.",
                                  "原子编号应为 {}，实际为 {}。每个分子的原子编号应从 1 连续递增。").format(atom_count, words[0])
            if problem or not words:
                atom_count = None
        elif section in ("moleculetype", "molecules"):
            count = _integer(words[1]) if len(words) >= 2 else None
            problem = None
            if (complete and len(words) != 2) or (len(words) >= 2 and (count == None or count < 0)):
                problem = _tr("Expected a name and a non-negative integer in [ {} ]", "[ {} ] 中需要一个名称和一个非负整数。").format(section)
            elif section == "moleculetype" and words:
                name = words[0]
                if name in molecule_types:
                    problem = _tr("Duplicate molecule type {} (first at line {})", "分子类型 {} 重复，首次出现在第 {} 行。").format(name, molecule_types[name])
                else:
                    molecule_types[name] = index
        else:
            problem = _gmx_link_problem(section, words, complete, atom_count)
        if problem:
            _diagnostic(report, "Error", index, problem)
    if continuation:
        _diagnostic(report, "Error", first_line, _tr("Continued line reaches the end of the file", "续行在文件末尾中断。"))
    for opening, _ in branches:
        _diagnostic(report, "Error", opening, _tr("Conditional block has no matching #endif", "条件块缺少对应的 #endif。"))
    if not section_count and not includes and not has_conditions and (topology or not (has_data or macros)):
        _diagnostic(report, "Error", 0, _tr("No topology sections or includes found", "未找到拓扑段或 #include 指令。"))
    if topology:
        for required in ("system", "molecules"):
            if required not in sections:
                if includes or deferred or required in conditional_sections:
                    _diagnostic(report, "Warning", 0, _tr("No unconditional local [ {} ] section. Check the expanded topology with grompp -pp", "当前文件没有无条件生效的 [ {} ] 段，请用 grompp -pp 核对展开后的拓扑。").format(required))
                else:
                    _diagnostic(report, "Error", 0, _tr("Missing [ {} ] section", "缺少 [ {} ] 段。").format(required))
            elif required not in populated and not (includes or has_conditions or deferred):
                _diagnostic(report, "Error", sections[required], _tr("Empty [ {} ] section", "[ {} ] 段为空。").format(required))
    if deferred or includes or has_conditions or "intermolecular_interactions" in sections:
        print(_tr("Run grompp for full validation, with -pp to write the expanded topology.",
                  "请用 grompp 做完整校验，并用 -pp 输出展开后的拓扑。"))
    _finish(report, _tr("GROMACS {} | Sections: {} | Includes: {}", "GROMACS {} | 段数：{} | 包含指令：{}").format("TOP" if topology else "ITP", section_count, includes))


def itp_check():
    """Check local ITP section order, atom numbering, interaction indices and preprocessor syntax."""
    _gmx_check(False)


def top_check():
    """Check local TOP section order, atom numbering and interaction indices. Use grompp -pp to inspect the expanded topology."""
    _gmx_check(True)


_LEAP_ARGUMENTS = {"source": (1, 1), "check": (1, 2), "loadpdb": (1, 1), "loadmol2": (1, 1),
                   "loadamberparams": (1, 1), "saveamberparm": (3, 3), "savepdb": (2, 2), "quit": (0, 0)}


def _leap_words(line):
    words = []
    current = []
    active = False
    quoted = False
    for char in line.elems():
        if char == '"':
            quoted = not quoted
            active = True
        elif not quoted and char == "#":
            break
        elif not quoted and char in " \t={}":
            if active:
                words.append(("".join(current), False))
                current = []
                active = False
            if char in "={}":
                words.append((char, True))
        else:
            current.append(char)
            active = True
    if active:
        words.append(("".join(current), False))
    return words, quoted


def _leap_command(report, number, words):
    if len(words) > 1 and words[1] == ("=", True):
        if words[0][1] or len(words) == 2:
            _diagnostic(report, "Error", number, _tr("Expected a variable and an expression around =", "等号两边应分别为变量和表达式。"))
            return False
        words = words[2:]
    if not words or words[0][1]:
        return False
    name = words[0][0].lower()
    bounds = _LEAP_ARGUMENTS.get(name)
    if bounds and (len(words) - 1 < bounds[0] or len(words) - 1 > bounds[1] or (name == "check" and not words[1][0])):
        usage = "check <unit> [parmset]" if name == "check" else name + _tr(" requires {} argument(s)", " 需要 {} 个参数。").format(bounds[0])
        _diagnostic(report, "Error", number, usage)
    return name == "check"


def leap_check():
    """Check a LEaP input script and its check <unit> [parmset] syntax. Run tleap to check loaded units and parameters."""
    report = _report()
    lists = []
    statement = []
    start = 0
    commands = 0
    checks = 0
    for number, line in enumerate(text().split("\n"), 1):
        words, quoted = _leap_words(line)
        if quoted:
            _diagnostic(report, "Error", number, _tr("Unclosed double quote", "双引号未闭合。"))
        if not words:
            continue
        if not statement:
            start = number
        statement.extend(words)
        for word in words:
            if word == ("{", True):
                lists.append(number)
            elif word == ("}", True):
                if lists:
                    lists.pop()
                else:
                    _diagnostic(report, "Error", number, _tr("Unmatched }", "右花括号 } 没有匹配的左花括号。"))
        if not lists:
            commands += 1
            checks += int(_leap_command(report, start, statement))
            statement = []
    for number in lists:
        _diagnostic(report, "Error", number, _tr("Unclosed { list", "用 { 开始的列表未闭合。"))
    if not commands and not statement:
        _diagnostic(report, "Error", 0, _tr("No LEaP commands found", "未找到 LEaP 命令。"))
    _finish(report, _tr("LEaP | Commands: {} | check calls: {}", "LEaP | 命令数：{} | check 调用：{}").format(commands, checks))


def _amber_fields(line, width):
    row = line.rstrip()
    return [row[start:start + width] for start in range(0, len(row), width)]


def inpcrd_check():
    """Check an AMBER ASCII coordinate or restart file (.inpcrd, .rst7, .restrt). Checks atom count, fixed-width coordinates, optional velocities and box."""
    report = _report()
    rows = text().split("\n")
    header = rows[1].split() if len(rows) > 1 else []
    atoms = _integer(header[0]) if header else None
    if atoms == None or atoms <= 0 or len(header) > 3:
        _diagnostic(report, "Error", 2 if len(rows) > 1 else 0, _tr("Expected a positive atom count, optional time and optional replica temperature", "需要正整数原子数，也可附带时间和副本温度。"))
        _finish(report, _tr("AMBER coordinates", "AMBER 坐标"))
        return
    for value, label in zip(header[1:], (_tr("time", "时间"), _tr("replica temperature", "副本温度"))):
        if _fortran_number(value) == None:
            _diagnostic(report, "Error", 2, _tr("Invalid restart {}", "重启记录的{}无效。").format(label))
    coordinate_rows = (atoms + 1) // 2
    tail = []
    total_rows = 0
    last_count = 6 if atoms % 2 == 0 else 3
    for number, raw in enumerate(rows[2:], 3):
        if not raw.strip():
            continue
        total_rows += 1
        fields = _amber_fields(raw, 12)
        values = [_fortran_number(field) for field in fields] if len(fields) <= 6 else []
        count = len(fields)
        if not values or None in values:
            _diagnostic(report, "Error", number, _tr("Expected up to six finite values in 12-character fields", "每行最多应有六个有限数值，每个字段宽 12 字符。"))
        if total_rows <= coordinate_rows:
            expected = last_count if total_rows == coordinate_rows else 6
            if count != expected:
                _diagnostic(report, "Error", number, _tr("Expected {} coordinate values on this line, found {}", "本行应有 {} 个坐标值，实际有 {} 个。").format(expected, count))
        else:
            # A single trailing record can contain either a box or velocities for a small system.
            tail.append((number, count, values))
    if total_rows < coordinate_rows:
        _diagnostic(report, "Error", 0, _tr("Truncated coordinates: {} atoms require {} coordinate rows, found {}", "坐标数据不完整：{} 个原子需要 {} 行坐标，实际有 {} 行。").format(atoms, coordinate_rows, total_rows))
    elif tail:
        box = None
        if len(tail) == 1 and (coordinate_rows != 1 or tail[0][1] != last_count):
            box = tail[0]
        elif len(tail) == coordinate_rows or len(tail) == coordinate_rows + 1:
            for index, (number, count, _) in enumerate(tail[:coordinate_rows], 1):
                expected = last_count if index == coordinate_rows else 6
                if count != expected:
                    _diagnostic(report, "Error", number, _tr("Expected {} velocity values on this line, found {}", "本行应有 {} 个速度值，实际有 {} 个。").format(expected, count))
            if len(tail) > coordinate_rows:
                box = tail[-1]
        else:
            _diagnostic(report, "Error", tail[0][0], _tr("Unexpected trailing rows: expected a box or {} velocity rows with an optional box", "末尾数据行不符合格式：应为盒子参数，或 {} 行速度数据后接可选的盒子参数。").format(coordinate_rows))
        if box:
            number, count, values = box
            if count not in (3, 6):
                _diagnostic(report, "Error", number, _tr("Box requires three lengths and optionally three angles", "盒子需要三个长度，可再提供三个角度。"))
            elif values and None not in values and (min(values) <= 0 or max(values[3:] or [0]) > 180):
                _diagnostic(report, "Error", number, _tr("Box lengths must be positive and angles must be in (0, 180] degrees", "盒子长度必须为正数，角度范围是 (0, 180] 度。"))
    _finish(report, _tr("AMBER coordinates | Atoms: {}", "AMBER 坐标 | 原子数：{}").format(atoms))


_AMBER_ATOM_ARRAYS = ("ATOM_NAME", "CHARGE", "MASS", "ATOM_TYPE_INDEX")
_AMBER_RESIDUE_ARRAYS = ("RESIDUE_LABEL", "RESIDUE_POINTER")
_AMBER_OPTIONAL_ARRAYS = ("ATOMIC_NUMBER", "AMBER_ATOM_TYPE", "RADII", "SCREEN")
_AMBER_TEXT_ARRAYS = ("ATOM_NAME", "RESIDUE_LABEL", "AMBER_ATOM_TYPE")
_AMBER_INT_ARRAYS = ("POINTERS", "ATOM_TYPE_INDEX", "RESIDUE_POINTER", "ATOMIC_NUMBER")
# POINTERS offsets for the record count and parameter count, then the record width.
_AMBER_INTERACTION_ARRAYS = {
    "BONDS_INC_HYDROGEN": (2, 15, 3), "BONDS_WITHOUT_HYDROGEN": (12, 15, 3),
    "ANGLES_INC_HYDROGEN": (4, 16, 4), "ANGLES_WITHOUT_HYDROGEN": (13, 16, 4),
    "DIHEDRALS_INC_HYDROGEN": (6, 17, 5), "DIHEDRALS_WITHOUT_HYDROGEN": (14, 17, 5),
}


def _amber_format(line):
    line = line.strip().lower()
    if not line.startswith("%format(") or not line.endswith(")"):
        return None
    body = line[8:-1].replace(" ", "")
    if "p" in body:
        body = body.split("p", 1)[1]
    digits = body.lstrip(_DIGITS)
    kind = digits[:1]
    if not kind or kind not in "aiedfg":
        return None
    width = _integer(digits[1:].split(".", 1)[0])
    if width == None or width <= 0 or width > 1024:
        return None
    return kind, width


def _amber_format_line(rows):
    for offset, raw in enumerate(rows, 1):
        if raw.strip() and not raw.startswith("%COMMENT"):
            return offset
    return 0


def _amber_integer_row(report, name, number, values, fields, offset, topology, previous):
    if not topology or not fields:
        return previous
    width = len(fields[0])
    atoms, types = topology[:2]
    if name == "ATOM_TYPE_INDEX":
        for column, value in enumerate(values):
            if value != None and (value < 1 or value > types):
                first = column * width + 1
                _diagnostic(report, "Error", number, _tr("ATOM_TYPE_INDEX {} is outside 1–{} (NTYPES)", "ATOM_TYPE_INDEX 的值 {} 超出 1–{}（NTYPES）的范围。").format(value, types), (first, first + len(fields[column])))
    elif name == "RESIDUE_POINTER":
        for column, value in enumerate(values):
            if value == None:
                continue
            first = column * width + 1
            if offset + column == 0 and value != 1:
                _diagnostic(report, "Error", number, _tr("The first RESIDUE_POINTER must be 1", "第一个 RESIDUE_POINTER 必须为 1。"), (first, first + len(fields[column])))
            elif value < 1 or value > atoms or value <= previous:
                _diagnostic(report, "Error", number, _tr("RESIDUE_POINTER {} must increase within 1–{} (NATOM)", "RESIDUE_POINTER 的值 {} 必须在 1–{}（NATOM）范围内递增。").format(value, atoms), (first, first + len(fields[column])))
            if 1 <= value and value <= atoms:
                previous = max(previous, value)
    return previous

def _amber_bonded_fields(report, name, rows, first_line, width, topology):
    _, parameter_index, size = _AMBER_INTERACTION_ARRAYS[name]
    atom_max = topology[0] - 1
    parameters = topology[parameter_index]
    # Atom indices are zero-based coordinate offsets. A negative third or
    # fourth dihedral offset carries AMBER flags.
    rules = [(0, atom_max, 3)] * (size - 1)
    if size == 5:
        rules[2] = (-atom_max, atom_max, 3)
        rules[3] = rules[2]
    rules.append((1, parameters, 1))
    count, invalid, issues = _check_fixed_width_integers(rows, width, rules, "%COMMENT", _REPORT_LIMIT)
    for location, field, value in issues:
        row, first, end = location
        if value == None:
            message = _tr("Invalid integer field in {}", "{} 中的整数字段无效。").format(name)
        elif field == size - 1:
            message = _tr("{} parameter index {} is outside 1–{}", "{} 的参数索引 {} 超出 1–{} 的范围。").format(name, value, parameters)
        else:
            message = _tr("{} has invalid atom offset {} for {} atoms", "{} 中的原子偏移 {} 对于 {} 个原子无效。").format(name, value, topology[0])
        _diagnostic(report, "Error", first_line + row, message, (first, end))
    report["Error"] += invalid - len(issues)
    return count

def _amber_array(report, name, block, topology = ()):
    number, rows, format_line = block
    layout = _amber_format(rows[format_line - 1]) if format_line else None
    if not layout:
        _diagnostic(report, "Error", number + format_line, _tr("Expected a supported %FORMAT for {}", "{} 需要受支持的 %FORMAT。").format(name))
        return None
    kind, width = layout
    expected = "a" if name in _AMBER_TEXT_ARRAYS else "i" if name in _AMBER_INT_ARRAYS or name in _AMBER_INTERACTION_ARRAYS else "edfg"
    if kind not in expected:
        _diagnostic(report, "Error", number + format_line, _tr("Unexpected field type for {} in %FORMAT", "{} 的 %FORMAT 字段类型错误。").format(name))
        return None
    if name in _AMBER_INTERACTION_ARRAYS:
        return _amber_bonded_fields(report, name, rows[format_line:], number + format_line + 1, width, topology)
    count = 0
    pointer_values = []
    previous = 0
    for offset, raw in enumerate(rows[format_line:], format_line + 1):
        if raw.startswith("%COMMENT") or not raw.strip():
            continue
        fields = _amber_fields(raw, width)
        if kind != "a":
            values = [_integer(field.strip()) for field in fields] if kind == "i" else [_fortran_number(field) for field in fields]
            if None in values:
                label = _tr("integer", "整数") if kind == "i" else _tr("numeric", "数值")
                _diagnostic(report, "Error", number + offset, _tr("Invalid {} field in {}", "{}字段无效，所在段：{}。").format(label, name))
            if name == "POINTERS":
                pointer_values.extend(values)
            elif name in ("ATOM_TYPE_INDEX", "RESIDUE_POINTER"):
                previous = _amber_integer_row(report, name, number + offset, values, fields, count, topology, previous)
        count += len(fields)
    return pointer_values if name == "POINTERS" else count


def prmtop_check():
    """Check AMBER PRMTOP/Parm7 array counts, atom types, residue boundaries and bonded references."""
    report = _report()
    source = text()
    pieces = source.split("\n%FLAG")
    if not pieces[0].startswith("%VERSION"):
        _diagnostic(report, "Error", 1, _tr("Expected an AMBER %VERSION header", "缺少 AMBER %VERSION 文件头。"))
    blocks = {}
    number = len(pieces[0].split("\n")) + 1
    for piece in pieces[1:]:
        rows = piece.split("\n")
        name = rows[0].strip()
        if not name or rows[0][:1] not in (" ", "\t") or len(name.split()) != 1:
            _diagnostic(report, "Error", number, _tr("Expected a section name after %FLAG", "%FLAG 后需要段名。"))
        elif name in blocks:
            _diagnostic(report, "Error", number, _tr("Duplicate %FLAG {}", "%FLAG {} 重复。").format(name[:80]))
        else:
            format_line = _amber_format_line(rows[1:])
            if not format_line or not rows[format_line].strip().upper().startswith("%FORMAT("):
                _diagnostic(report, "Error", number + format_line, _tr("Expected %FORMAT after %FLAG {}", "%FLAG {} 后需要 %FORMAT。").format(name[:80]))
            blocks[name] = (number, rows[1:], format_line)
        number += len(rows)
    if "POINTERS" not in blocks:
        _diagnostic(report, "Error", 0, _tr("Missing %FLAG POINTERS", "缺少 %FLAG POINTERS。"))
        _finish(report, _tr("AMBER topology | Sections: {}", "AMBER 拓扑 | 段数：{}").format(len(blocks)))
        return
    pointers = _amber_array(report, "POINTERS", blocks["POINTERS"])
    if pointers == None or len(pointers) < 30 or None in pointers or pointers[0] <= 0 or pointers[11] <= 0:
        _diagnostic(report, "Error", blocks["POINTERS"][0], _tr("Expected at least 30 POINTERS integers with positive NATOM and NRES", "POINTERS 至少需要 30 个整数，且 NATOM 和 NRES 必须为正数。"))
        _finish(report, _tr("AMBER topology | Sections: {}", "AMBER 拓扑 | 段数：{}").format(len(blocks)))
        return
    atoms = pointers[0]
    residues = pointers[11]
    if pointers[1] <= 0:
        _diagnostic(report, "Error", blocks["POINTERS"][0], _tr("NTYPES in POINTERS must be positive", "POINTERS 中的 NTYPES 必须为正数。"))
    for name in _AMBER_ATOM_ARRAYS + _AMBER_RESIDUE_ARRAYS + _AMBER_OPTIONAL_ARRAYS + tuple(_AMBER_INTERACTION_ARRAYS):
        interaction = _AMBER_INTERACTION_ARRAYS.get(name)
        expected = residues if name in _AMBER_RESIDUE_ARRAYS else atoms
        if interaction:
            count_index, parameter_index, size = interaction
            if min(pointers[count_index], pointers[parameter_index]) < 0:
                _diagnostic(report, "Error", blocks["POINTERS"][0], _tr("POINTERS counts for {} must be nonnegative", "POINTERS 中 {} 的计数不能为负数。").format(name))
                continue
            expected = pointers[count_index] * size
        block = blocks.get(name)
        if block == None:
            if name not in _AMBER_OPTIONAL_ARRAYS and expected:
                _diagnostic(report, "Error", 0, _tr("Missing %FLAG {}", "缺少 %FLAG {}。").format(name))
            continue
        count = _amber_array(report, name, block, topology = pointers)
        if count != None and count != expected:
            _diagnostic(report, "Error", block[0], _tr("{} contains {} fields, expected {} from POINTERS", "{} 中有 {} 个字段，POINTERS 指定的数量是 {}。").format(name, count, expected))
    _finish(report, _tr("AMBER topology | Sections: {} | Atoms: {} | Residues: {}", "AMBER 拓扑 | 段数：{} | 原子数：{} | 残基数：{}").format(len(blocks), atoms, residues))
