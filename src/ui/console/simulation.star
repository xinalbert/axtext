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
_MDP_INTEGER_KEYS = ("nsteps", "nstlist", "nstlog", "nstenergy", "nstxout", "nstvout", "nstxout-compressed", "gen-seed")
_MDP_REAL_KEYS = ("dt", "emtol", "emstep", "rlist", "rcoulomb", "rvdw", "gen-temp")
_PACKMOL_VOLUMES = {"box": 6, "cube": 4, "sphere": 4, "ellipsoid": 7, "cylinder": 8}
_PACKMOL_SURFACES = {"plane": 4, "xygauss": 6}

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

def mdp_check():
    """Check GROMACS MDP assignments and duplicate keys. Empty values use defaults."""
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
                    _diagnostic(report, "Error", number, _tr("Duplicate parameter {} (first set on line {})", "参数 {} 重复，首次出现在第 {} 行。").format(key[:80], seen[key]))
                else:
                    seen[key] = number
                if key in _MDP_INTEGER_KEYS and _integer(value) == None:
                    _diagnostic(report, "Error", number, _tr("{} requires an integer", "{} 需要整数。").format(key))
                elif key in _MDP_REAL_KEYS and parse_number(value) == None:
                    _diagnostic(report, "Error", number, _tr("{} requires a finite number", "{} 需要有限数值。").format(key))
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
    """Check Packmol structure and atoms blocks, required directives and common restraints."""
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
            elif key == "filetype" and len(values) != 1:
                _diagnostic(report, "Error", number, _tr("Expected one format after filetype", "filetype 后需要一个格式名称。"))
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

_GMX_LINK_COLUMNS = {"bonds": 2, "pairs": 2, "pairs_nb": 2, "angles": 3, "dihedrals": 4,
                     "constraints": 2, "settles": 1, "position_restraints": 1}


def _gmx_index(value):
    index = _integer(value)
    return index != None and index > 0


def _gmx_row_problem(section, words):
    if section == "moleculetype" or section == "molecules":
        count = _integer(words[1]) if len(words) == 2 else None
        if count == None or count < 0:
            return _tr("Expected a name and a non-negative integer in [ {} ]", "[ {} ] 中需要一个名称和一个非负整数。").format(section)
    elif section == "atoms":
        if len(words) < 6 or not _gmx_index(words[0]) or _integer(words[2]) == None or _integer(words[5]) == None:
            return _tr("Expected atom number, type, residue number, residue name, atom name and charge group in [ atoms ]", "[ atoms ] 中需要原子序号、原子类型、残基序号、残基名、原子名和电荷组。")
    elif section in _GMX_LINK_COLUMNS:
        columns = _GMX_LINK_COLUMNS[section]
        if len(words) <= columns or any([not _gmx_index(word) for word in words[:columns]]):
            return _tr("Expected {} positive atom indices and a function in [ {} ]", "需要 {} 个正整数原子序号和 [ {} ] 的函数类型。").format(columns, section)
    return None


def _gmx_check(topology):
    report = _report()
    sections = {}
    branches = []
    section = ""
    section_count = 0
    includes = 0
    has_conditions = False
    conditional_system_sections = False
    populated = {}
    for index, raw in enumerate(text().split("\n"), 1):
        line = raw.split(";", 1)[0].strip()
        if not line:
            continue
        if line.startswith("#"):
            directive = line[1:].split(None, 1)
            key = directive[0] if directive else ""
            value = directive[1].strip() if len(directive) > 1 else ""
            if key == "include":
                includes += 1
                if len(value) < 3 or (value[:1], value[-1:]) not in (("\"", "\""), ("<", ">")):
                    _diagnostic(report, "Error", index, _tr('Expected #include "file" or #include <file>', "应使用 #include \"file\" 或 #include <file>。"))
            elif key in ("ifdef", "ifndef"):
                has_conditions = True
                branches.append((index, section, None))
                if len(value.split()) != 1:
                    _diagnostic(report, "Error", index, _tr("Expected one macro name after #{}", "#{} 后需要一个宏名。").format(key))
            elif key == "else" or key == "endif":
                if not branches:
                    _diagnostic(report, "Error", index, _tr("Unmatched #{}", "#{} 没有匹配的条件指令。").format(key))
                else:
                    opening, original_section, then_section = branches.pop()
                    if key == "else":
                        if then_section != None:
                            _diagnostic(report, "Error", index, _tr("Duplicate #else for line {}", "第 {} 行开始的条件块含重复的 #else。").format(opening))
                        branches.append((opening, original_section, section))
                        section = original_section
                    elif (original_section if then_section == None else then_section) != section:
                        section = ""
            continue
        if line.startswith("["):
            section = line[1:-1].strip() if line.endswith("]") else ""
            if not section or len(section.split()) != 1 or section.strip(_KEY_CHARS):
                _diagnostic(report, "Error", index, _tr("Expected a section header such as [ atoms ]", "需要类似 [ atoms ] 的段标题。"))
                section = ""
            else:
                section_count += 1
                sections.setdefault(section, index)
                if branches and section in ("system", "molecules"):
                    conditional_system_sections = True
            continue
        if section in ("system", "molecules"):
            populated[section] = True
        if not section and not includes and not has_conditions and not sections:
            _diagnostic(report, "Error", index, _tr("Data appears before any section header", "数据行出现在第一个段标题之前。"))
        elif section in _GMX_LINK_COLUMNS or section in ("moleculetype", "molecules", "atoms"):
            problem = _gmx_row_problem(section, line.split())
            if problem:
                _diagnostic(report, "Error", index, problem)
    for opening, _, _ in branches:
        _diagnostic(report, "Error", opening, _tr("Conditional block has no matching #endif", "条件块缺少对应的 #endif。"))
    if not section_count and not includes:
        _diagnostic(report, "Error", 0, _tr("No topology sections or includes found", "未找到拓扑段或 #include 指令。"))
    if topology and not conditional_system_sections:
        for required in ("system", "molecules"):
            if required not in sections and includes:
                _diagnostic(report, "Warning", 0, _tr("No local [ {} ] section. Check included files with grompp", "当前文件没有 [ {} ] 段，请用 grompp 核对包含文件。").format(required))
            elif required not in sections:
                _diagnostic(report, "Error", 0, _tr("Missing [ {} ] section", "缺少 [ {} ] 段。").format(required))
            elif required not in populated and not includes and not has_conditions:
                _diagnostic(report, "Error", sections[required], _tr("Empty [ {} ] section", "[ {} ] 段为空。").format(required))
    if not has_conditions and "system" in sections and sections.get("molecules", sections["system"]) < sections["system"]:
        _diagnostic(report, "Error", sections["molecules"], _tr("[ molecules ] must follow [ system ]", "[ molecules ] 必须在 [ system ] 之后。"))
    _finish(report, _tr("GROMACS {} | Sections: {} | Includes: {}", "GROMACS {} | 段数：{} | 包含指令：{}").format("TOP" if topology else "ITP", section_count, includes))


def itp_check():
    """Check local GROMACS ITP sections, common column layouts and preprocessor blocks."""
    _gmx_check(False)


def top_check():
    """Check GROMACS TOP sections, common column layouts and preprocessor blocks. Use grompp for include and force-field checks."""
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


def _amber_array(report, name, block, pointers = False):
    number, rows, format_line = block
    layout = _amber_format(rows[format_line - 1]) if format_line else None
    if not layout:
        _diagnostic(report, "Error", number + format_line, _tr("Expected a supported %FORMAT for {}", "{} 需要受支持的 %FORMAT。").format(name))
        return None
    kind, width = layout
    expected = "a" if name in _AMBER_TEXT_ARRAYS else "i" if name in _AMBER_INT_ARRAYS else "edfg"
    if kind not in expected:
        _diagnostic(report, "Error", number + format_line, _tr("Unexpected field type for {} in %FORMAT", "{} 的 %FORMAT 字段类型错误。").format(name))
        return None
    count = 0
    pointer_values = []
    for offset, raw in enumerate(rows[format_line:], format_line + 1):
        if raw.startswith("%COMMENT") or not raw.strip():
            continue
        fields = _amber_fields(raw, width)
        count += len(fields)
        if kind != "a":
            values = [_integer(field.strip()) for field in fields] if kind == "i" else [_fortran_number(field) for field in fields]
            if None in values:
                label = _tr("integer", "整数") if kind == "i" else _tr("numeric", "数值")
                _diagnostic(report, "Error", number + offset, _tr("Invalid {} field in {}", "{}字段无效，所在段：{}。").format(label, name))
            if pointers:
                pointer_values.extend(values)
    return pointer_values if pointers else count


def prmtop_check():
    """Check an AMBER percent-flag topology (.prmtop, .parm7). Checks POINTERS and common atom and residue arrays."""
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
    pointers = _amber_array(report, "POINTERS", blocks["POINTERS"], pointers = True)
    if pointers == None or len(pointers) < 30 or None in pointers or pointers[0] <= 0 or pointers[11] <= 0:
        _diagnostic(report, "Error", blocks["POINTERS"][0], _tr("Expected at least 30 POINTERS integers with positive NATOM and NRES", "POINTERS 至少需要 30 个整数，且 NATOM 和 NRES 必须为正数。"))
        _finish(report, _tr("AMBER topology | Sections: {}", "AMBER 拓扑 | 段数：{}").format(len(blocks)))
        return
    atoms = pointers[0]
    residues = pointers[11]
    for name in _AMBER_ATOM_ARRAYS + _AMBER_RESIDUE_ARRAYS + _AMBER_OPTIONAL_ARRAYS:
        block = blocks.get(name)
        if block == None:
            if name not in _AMBER_OPTIONAL_ARRAYS:
                _diagnostic(report, "Error", 0, _tr("Missing %FLAG {}", "缺少 %FLAG {}。").format(name))
            continue
        count = _amber_array(report, name, block)
        expected = residues if name in _AMBER_RESIDUE_ARRAYS else atoms
        if count != None and count != expected:
            _diagnostic(report, "Error", block[0], _tr("{} contains {} fields, expected {} from POINTERS", "{} 中有 {} 个字段，POINTERS 指定的数量是 {}。").format(name, count, expected))
    _finish(report, _tr("AMBER topology | Sections: {} | Atoms: {} | Residues: {}", "AMBER 拓扑 | 段数：{} | 原子数：{} | 残基数：{}").format(len(blocks), atoms, residues))
