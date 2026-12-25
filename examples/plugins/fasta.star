def _append_record(records, identifier, length):
    if length == 0:
        fail("Empty FASTA record: {}".format(identifier))
    records.append((identifier, length))

def _lengths(content):
    records = []
    identifier = None
    length = 0
    for index, raw in enumerate(content.split("\n")):
        if raw.startswith(">"):
            if identifier != None:
                _append_record(records, identifier, length)
            header = raw[1:].split()
            if not header:
                fail("Missing FASTA identifier on line {}".format(index + 1))
            identifier = header[0]
            length = 0
        else:
            sequence = raw.split()
            if sequence:
                if identifier == None:
                    fail("Expected a FASTA header before line {}".format(index + 1))
                length += len("".join(sequence))
    if identifier == None:
        fail("No FASTA records found")
    _append_record(records, identifier, length)
    return records

def fasta_stats():
    """Title: FASTA Summary
    Report the record count and total, shortest, and longest sequence lengths in the active FASTA document.
    @locale zh-CN
    Title: FASTA 序列概览
    统计当前 FASTA 文档的记录数、总长度、最短和最长序列长度。
    """
    lengths = [length for _, length in _lengths(text())]
    total = 0
    for length in lengths:
        total += length
    print("Records: {} | Total: {} | Shortest: {} | Longest: {}".format(
        len(lengths), total, min(lengths), max(lengths),
    ))

def fasta_lengths():
    """Title: FASTA Sequence Lengths
    List identifiers and sequence lengths for the first 100 records in the active FASTA document.
    @locale zh-CN
    Title: FASTA 逐条长度
    列出当前 FASTA 文档前 100 条记录的标识符和序列长度。
    """
    records = _lengths(text())
    print("ID\tLength")
    for identifier, length in records[:100]:
        print("{}\t{}".format(identifier, length))
    if len(records) > 100:
        print("Showing 100 of {} records".format(len(records)))
