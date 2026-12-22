def clean():
    run("trim-lines")
    run("remove-blank-lines")

def deduplicate():
    run("trim-lines")
    run("unique-lines")

def sort_unique():
    run("trim-lines")
    run("remove-blank-lines")
    run("unique-lines")
    run("sort-lines")
