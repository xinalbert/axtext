_BASES = "ACGTUN"
_NUCLEOTIDES = "ACGTURYSWKMBDHVN"
_FASTA_NUCLEOTIDES = _NUCLEOTIDES + _NUCLEOTIDES.lower()
_FASTQ_BASES = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz.-"
_FASTQ_QUALITY = "".join([chr(value) for value in range(33, 127)])

_DNA_BASES = "ACGTRYSWKMBDHVN"
_RNA_BASES = "ACGURYSWKMBDHVN"
_DNA_COMPLEMENTS = "TGCAYRSWMKVHDBN"
_RNA_COMPLEMENTS = "UGCAYRSWMKVHDBN"

def _lines(content):
    return (content[:-1] if content.endswith("\n") else content).split("\n")

def _fasta_record(header, identifier, lines, parts):
    if not parts:
        fail("Empty FASTA record: " + identifier)
    return (header, identifier, lines, "".join(parts))

def _fasta(content):
    records = []
    header = None
    identifier = None
    lines = []
    parts = []
    for index, line in enumerate(_lines(content)):
        if line.startswith(">"):
            if identifier != None:
                records.append(_fasta_record(header, identifier, lines, parts))
            names = line[1:].split()
            if not names:
                fail("Missing FASTA identifier on line {}".format(index + 1))
            header = line
            identifier = names[0]
            lines = []
            parts = []
        else:
            part = "".join(line.split())
            if identifier != None:
                lines.append(line)
                if part:
                    parts.append(part)
            elif part:
                fail("Expected a FASTA header before line {}".format(index + 1))
    if identifier == None:
        fail("No FASTA records found")
    records.append(_fasta_record(header, identifier, lines, parts))
    return records

def _length_summary(label, lengths, total):
    return "{}: {} | Total: {} | Shortest: {} | Longest: {}".format(
        label, len(lengths), total, min(lengths), max(lengths),
    )

def _total(values):
    total = 0
    for value in values:
        total += value
    return total

def _decimal(numerator, denominator, scale = 1):
    scaled = (numerator * scale * 100 + denominator // 2) // denominator
    return "{}.{}".format(scaled // 100, str(100 + scaled % 100)[1:])

def fasta_stats():
    """Count FASTA records and show their total, shortest, and longest sequence lengths."""
    lengths = [len(sequence) for _, _, _, sequence in _fasta(text())]
    print(_length_summary("Records", lengths, _total(lengths)))

def fasta_lengths():
    """Show identifiers and lengths for up to 100 FASTA records."""
    records = _fasta(text())
    print("ID\tLength")
    for _, identifier, _, sequence in records[:100]:
        preview = identifier if len(identifier) <= 120 else identifier[:119] + "…"
        print("{}\t{}".format(preview, len(sequence)))
    if len(records) > 100:
        print("Showing 100 of {} records".format(len(records)))

def _record_base_counts(identifier, sequence):
    if sequence.strip(_FASTA_NUCLEOTIDES):
        fail("Invalid nucleotide in FASTA record: " + identifier)
    upper = sequence.upper()
    return [upper.count(base) for base in _BASES.elems()]

def _base_counts():
    counts = [0] * len(_BASES)
    total = 0
    for _, identifier, _, sequence in _fasta(text()):
        total += len(sequence)
        for i, count in enumerate(_record_base_counts(identifier, sequence)):
            counts[i] += count
    return counts, total - _total(counts)

def fasta_count():
    """Count A, C, G, T, U, N and other IUPAC ambiguity symbols."""
    counts, other = _base_counts()
    columns = ["{}: {}".format(base, count) for base, count in zip(_BASES.elems(), counts)]
    columns.append("Other: {}".format(other))
    print(" | ".join(columns))

def _gc_counts(counts):
    a, c, g, t, u, _ = counts
    return g + c, a + c + g + t + u

def fasta_gc():
    """Report G+C as a percentage of A+C+G+T+U across all records."""
    counts, _ = _base_counts()
    gc, called = _gc_counts(counts)
    if called:
        print("GC: {}% ({}/{})".format(_decimal(gc, called, 100), gc, called))
    else:
        print("GC: N/A (no A, C, G, T, or U bases)")

def _replace_lines(lines, original):
    result = "\n".join(lines)
    replace_text(result + "\n" if original.endswith("\n") else result.rstrip("\n"))

def fasta_table():
    """Convert nucleotide FASTA to TSV with one row per record."""
    content = text()
    lines = ["ID\tLength\tGC (%)"]
    for _, identifier, _, sequence in _fasta(content):
        gc, called = _gc_counts(_record_base_counts(identifier, sequence))
        percent = _decimal(gc, called, 100) if called else "NA"
        lines.append("{}\t{}\t{}".format(identifier, len(sequence), percent))
    _replace_lines(lines, content)

def fasta_revcomp():
    """Reverse-complement all records, preserving headers, case, and sequence line widths.
    Usage: [dna|rna]
    Example: dna
    Example: rna
    """
    options = args()
    if len(options) > 1 or (options and options[0] not in ("dna", "rna")):
        fail("Expected dna or rna")
    content = text()
    result = []
    for header, identifier, lines, sequence in _fasta(content):
        rna = options == ["rna"] if options else ("U" in sequence or "u" in sequence)
        bases = _RNA_BASES if rna else _DNA_BASES
        complements = _RNA_COMPLEMENTS if rna else _DNA_COMPLEMENTS
        alphabet = bases + bases.lower()
        if sequence.strip(alphabet):
            fail("Invalid nucleotide for {} in FASTA record: {}".format("RNA" if rna else "DNA", identifier))
        reverse = translate(sequence[::-1], alphabet, complements + complements.lower())
        start = 0
        result.append(header)
        for line in lines:
            end = start + len("".join(line.split()))
            result.append(reverse[start:end])
            start = end
    _replace_lines(result, content)

def _integer(value):
    if not value or value.strip("0123456789"):
        fail("Expected a non-negative integer: " + value)
    return int(value)

def fasta_wrap():
    """Wrap sequence lines to a given width. The default is 60.
    Usage: [width]
    Example: 80
    Example: 120
    """
    options = args()
    if len(options) > 1:
        fail("Expected a single width")
    width = _integer(options[0]) if options else 60
    if width == 0:
        fail("Width must be greater than zero")
    content = text()
    result = []
    for header, _, _, sequence in _fasta(content):
        result.append(header)
        step = min(width, len(sequence))
        for start in range(0, len(sequence), step):
            result.append(sequence[start:start + step])
    _replace_lines(result, content)

def fasta_filter():
    """Keep whole records within the inclusive length bounds.
    Usage: <min> [max]
    Example: 100
    Example: 100 1000
    """
    options = args()
    if len(options) < 1 or len(options) > 2:
        fail("Expected a minimum length and an optional maximum length")
    minimum = _integer(options[0])
    maximum = _integer(options[1]) if len(options) == 2 else None
    if maximum != None and maximum < minimum:
        fail("Maximum length must be at least the minimum")
    content = text()
    records = _fasta(content)
    result = []
    kept = 0
    for header, _, lines, sequence in records:
        length = len(sequence)
        if length >= minimum and (maximum == None or length <= maximum):
            result.append(header)
            result.extend(lines)
            kept += 1
    if not kept:
        fail("No FASTA records match the requested lengths")
    if kept < len(records):
        _replace_lines(result, content)
    print("Kept {} of {} FASTA records".format(kept, len(records)))

def fastq_stats():
    """Count reads and report total, shortest, longest, and mean read length."""
    lengths = []
    identifier = None
    remaining = None
    length = 0
    for index, line in enumerate(_lines(text())):
        if identifier == None:
            names = line[1:].split() if line.startswith("@") else []
            if not names:
                fail("Expected a FASTQ header on line {}".format(index + 1))
            identifier = names[0]
            length = 0
        elif remaining == None:
            if line.startswith("+"):
                if not length:
                    fail("Empty FASTQ read: " + identifier)
                names = line[1:].split()
                if names and names[0] != identifier:
                    fail("FASTQ identifier after + does not match: " + identifier)
                remaining = length
            else:
                if not line or line.strip(_FASTQ_BASES):
                    fail("Invalid FASTQ sequence on line {}".format(index + 1))
                length += len(line)
        else:
            if not line or line.strip(_FASTQ_QUALITY):
                fail("Invalid FASTQ quality on line {}".format(index + 1))
            remaining -= len(line)
            if remaining < 0:
                fail("FASTQ sequence and quality lengths differ: " + identifier)
            if remaining == 0:
                lengths.append(length)
                identifier = None
                remaining = None
    if identifier != None:
        fail("Incomplete FASTQ record: " + identifier)
    total = _total(lengths)
    print("{} | Mean: {}".format(_length_summary("Reads", lengths, total), _decimal(total, len(lengths))))
