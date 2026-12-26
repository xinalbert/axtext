# Bundled format plugins

## Tables

Keep TSV and Markdown table commands in [table.star](../../../../src/ui/console/table.star).
The TSV column check uses located diagnostics so the console can link to the
row and the editor can underline it. For a table transform that replaces a
single selection, read that selection with `selection(single = True)`.
`bundled_markdown_table_replaces_only_one_selection` checks multiple ranges,
single-selection replacement, and undo.

## FASTA and FASTQ

Keep the bundled commands in [sequence.star](../../../../src/ui/console/sequence.star).
Use `translate()` for per-character maps over long sequences. An interpreted
loop reached the execution limit on a 300,000-character sequence.
`bundled_fasta_edits_keep_whole_records_and_undo_once` covers that input as well
as the argument prompt, line endings, and undo. In FASTQ, consume quality by
sequence length so a quality line beginning with `@` or `+` stays in the
current record.

## Molecular simulation files

Keep the read-only checks in [simulation.star](../../../../src/ui/console/simulation.star).
`bundled_simulation_checks_report_line_numbers_and_preserve_documents` checks
marks and their removal. The
`bundled_simulation_input_checks_accept_native_syntax_and_locate_errors` test
covers the engine inputs, GRO, MDIN, and visualization scripts, including help
and completion.

- Use a specific suffix or filename for syntax associations that share
  `.in`, `.inp`, or `.conf`. The grammar test checks that generic inputs
  and an existing `in.py` retain their own associations.
- GRO frames can have blank titles. Infer the coordinate width from the
  decimal positions and accept concatenated frames. Velocity fields use the
  same width with one additional decimal place. The native scan covers large
  coordinate files within the plugin budget and returns bounded field issues
  for localization in Starlark.
- LAMMPS `run 0` and NAMD `run norepeat <steps>` are valid. Accept LAMMPS
  substitutions and NAMD Tcl expressions without evaluating them. CP2K
  accepts local `&END` without a name. Resolve include-dependent sections
  and conditional input in CP2K.
- In AMBER MDIN and Quantum ESPRESSO namelists, a slash in a quoted value
  leaves the namelist open. MDIN can contain group masks after its
  namelists. For Quantum ESPRESSO, `K_POINTS gamma` has no grid row and
  `ATOMIC_POSITIONS crystal_sg` can describe symmetry-reduced positions.
  Use a name-to-position map for namelist ordering. The bundled Starlark
  runtime has no tuple `index()` method.
- PyMOL PML permits semicolons inside parenthesized selections such as
  `(c;A and n;CA)`. Join backslash-continued rows and keep embedded Python,
  data, and skip blocks opaque to the PML checker until their terminator.
  ChimeraX CXC can separate commands with semicolons, and `#1/A:10@CA`
  after a command is a model and atom selector. Keep quoted separators and
  selector apostrophes inside their arguments. The interpreted character loop
  exhausted 200,000 ticks on long scripts. Keep the scan in
  [viewer.rs](../../../../src/ui/console/plugin/script/viewer.rs) and localize
  its bounded issues in Starlark. The test
  `bundled_viewer_checks_report_late_errors_in_long_scripts` checks Unicode
  diagnostic columns after 4,000 PML or 10,000 CXC rows. Verify changes on
  the `.pml` and `.cxc` examples shipped with the applications when available.

- For GROMACS MDP, accept empty assignment values and embedded equals signs
  in values such as preprocessor definitions. For explicit `tc-grps`,
  compare both list lengths to the group count. Keep `nsteps = -1` valid
  and apply the positive `dt` rule to dynamics integrators.
- For GROMACS topologies, start atom numbering at 1 for each local
  `[ moleculetype ]`. Compare local interaction indices against a known atom
  count. The `[ intermolecular_interactions ]` section uses system-wide indices.
  Accept include-only ITPs and ITP fragments supplied with context by a parent
  topology. Join continued data lines and allow residue insertion codes such
  as `42A`. Preserve diagnostics for literal fields before a macro token.
  Use `grompp -pp` for verification that depends on preprocessing. The
  bundled simulation test covers both local errors and these accepted forms.
- For AMBER ASCII coordinates and velocities, split values into 12-character
  fields. Full-width negative fields can touch, and odd atom counts leave
  three values on the last row of each block. Preserve the blank title and
  optional replica temperature when checking restart headers.
- For AMBER topologies, the without-hydrogen bonded array sizes use MBONA,
  MTHETA, and MPHIA. Interpret the atom fields as zero-based coordinate
  offsets in multiples of three. The third and fourth dihedral offsets
  can carry a sign. Use the host's fixed-width scan for bonded arrays.
  Iterating their fields in Starlark exhausted the execution budget on
  existing sample topologies. Keep the AMBER rules and diagnostics in
  `simulation.star`.
- For Packmol, an omitted `number` can result in a warning underline on its
  structure declaration even when the error count is zero. The `filetype`
  values are `pdb`, `xyz`, and `tinker`. Unknown directives can depend on
  the Packmol version, so warn unless the checker has a concrete correction.
- For PDB residue checks, retain the insertion code in `MODRES` matching and
  split peptide segments at `TER` even when the chain ID repeats. Keep
  terminal template guidance informational when the coordinate file lacks
  chemistry or force-field context. Packmol can write small molecules as
  `ATOM` records. Require `N`, `CA`, and `C` before reporting an unrecognized
  `ATOM` name as peptide-like.
  `bundled_pdb_check_reports_residue_templates_and_chain_termini` also covers
  water after the polymer.
