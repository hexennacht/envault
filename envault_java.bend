import Base

# Domain model for envault Java 17+/21+ + Visual Studio Code integration.
# Every function here corresponds 1:1 to invariants enforced in LAWS.bend and tested in Rust.

# --- 1. Advisory Java 17+ Version Logic ---

def min_java_project_version() -> Nat:
  17n

def is_java_supported(major: Nat, min_req: Nat) -> Bool:
  Nat.is_ge(major, min_req)

def is_java_project_supported(major: Nat) -> Bool:
  is_java_supported(major, min_java_project_version())

# --- 2. Two-Pass Project Detection (Closest .envault -> Closest Build Marker) ---

type DirMarkers is Data:
  DirMarkers{id: Nat, has_envault: Bool, has_build: Bool}

def find_envault(dirs: List<&2, DirMarkers>) -> Maybe<&2, Nat>:
  match dirs:
    case Nil{}:
      None{}
    case DirMarkers{id, has_envault, _} <> rest:
      match has_envault:
        case True{}:
          Some{id}
        case False{}:
          find_envault(rest)

def find_build(dirs: List<&2, DirMarkers>) -> Maybe<&2, Nat>:
  match dirs:
    case Nil{}:
      None{}
    case DirMarkers{id, _, has_build} <> rest:
      match has_build:
        case True{}:
          Some{id}
        case False{}:
          find_build(rest)

def pick_first_some(a: Maybe<&2, Nat>, b: Maybe<&2, Nat>) -> Maybe<&2, Nat>:
  match a:
    case Some{v}:
      Some{v}
    case None{}:
      b

# Pass 1: closest ancestor with .envault; Pass 2: closest ancestor with build marker (run in parallel).
def detect_two_pass(+dirs: List<&2, DirMarkers>) -> Maybe<&2, Nat>:
  e b = find_envault(dirs) find_build(dirs)
  pick_first_some(e, b)

# --- 3. Path Normalization & Resource/Build Output Guards ---

type Segment is Data:
  SegDot{}
  SegDotDot{}
  SegSrc{}
  SegMain{}
  SegTest{}
  SegResources{}
  SegTarget{}
  SegBuild{}
  SegOut{}
  SegBin{}
  SegOther{}

def push_norm(seg: Segment, rev_acc: List<&2, Segment>) -> List<&2, Segment>:
  match seg:
    case SegDot{}:
      rev_acc
    case SegDotDot{}:
      match rev_acc:
        case Nil{}:
          Nil{}
        case _ <> tail:
          tail
    case s:
      s <> rev_acc

def normalize_go(segs: List<&2, Segment>, rev_acc: List<&2, Segment>) -> List<&2, Segment>:
  match segs:
    case Nil{}:
      List.reverse(&2, Segment, rev_acc)
    case h <> t:
      normalize_go(t, push_norm(h, rev_acc))

def normalize_path(segs: List<&2, Segment>) -> List<&2, Segment>:
  normalize_go(segs, Nil{})

def is_build_output_seg(s: Segment) -> Bool:
  match s:
    case SegTarget{}:
      True{}
    case SegBuild{}:
      True{}
    case SegOut{}:
      True{}
    case SegBin{}:
      True{}
    case _:
      False{}

def is_src_resources_tail(segs: List<&2, Segment>) -> Bool:
  match segs:
    case SegMain{} <> SegResources{} <> _:
      True{}
    case SegTest{} <> SegResources{} <> _:
      True{}
    case _ <> SegResources{} <> _:
      True{}
    case _:
      False{}

def is_blocked_clean(segs: List<&2, Segment>) -> Bool:
  match segs:
    case Nil{}:
      False{}
    case SegSrc{} <> +rest:
      Bool.or(is_src_resources_tail(rest), is_blocked_clean(rest))
    case h <> t:
      Bool.or(is_build_output_seg(h), is_blocked_clean(t))

def is_blocked_path(segs: List<&2, Segment>) -> Bool:
  is_blocked_clean(normalize_path(segs))

# --- 4. Key Charset & .env Escaping Round-Trip ---

type KeyChar is Data:
  KcAlpha{}
  KcDigit{}
  KcUnderscore{}
  KcBad{}

def is_key_start(c: KeyChar) -> Bool:
  match c:
    case KcAlpha{}:
      True{}
    case KcUnderscore{}:
      True{}
    case _:
      False{}

def is_key_cont(c: KeyChar) -> Bool:
  match c:
    case KcAlpha{}:
      True{}
    case KcDigit{}:
      True{}
    case KcUnderscore{}:
      True{}
    case KcBad{}:
      False{}

def is_valid_key_tail(cs: List<&2, KeyChar>) -> Bool:
  match cs:
    case Nil{}:
      True{}
    case c <> rest:
      Bool.and(is_key_cont(c), is_valid_key_tail(rest))

def is_valid_env_key(cs: List<&2, KeyChar>) -> Bool:
  match cs:
    case Nil{}:
      False{}
    case c <> rest:
      Bool.and(is_key_start(c), is_valid_key_tail(rest))

type ValChar is Data:
  VcPlain{}
  VcSpace{}
  VcQuote{}
  VcBackslash{}
  VcNewline{}
  VcHash{}
  VcDollar{}

def has_newline(vs: List<&2, ValChar>) -> Bool:
  match vs:
    case Nil{}:
      False{}
    case VcNewline{} <> _:
      True{}
    case _ <> rest:
      has_newline(rest)

def wrap_if_no_newline(vs: List<&2, ValChar>, nl: Bool) -> Maybe<&2, List<&2, ValChar>>:
  match nl:
    case True{}:
      None{}
    case False{}:
      Some{vs}

# Serializes a .env value cleanly; rejects raw newlines (no line injection).
def serialize_env_val(+vs: List<&2, ValChar>) -> Maybe<&2, List<&2, ValChar>>:
  wrap_if_no_newline(vs, has_newline(vs))

def parse_env_val(+enc: List<&2, ValChar>) -> Maybe<&2, List<&2, ValChar>>:
  wrap_if_no_newline(enc, has_newline(enc))

# --- 5. Export Safety Classifier & Atomic Validation State ---

type Platform is Data:
  Unix{}
  Windows{}

type GitStatus is Data:
  GitIgnored{}
  GitUntracked{}
  GitTracked{}
  GitUnknown{}
  NotARepo{}

type TargetKind is Data:
  StdoutTtyOrPipe{}
  StdoutRegularFile{}
  FileTarget{is_symlink: Bool, is_blocked_dir: Bool, git: GitStatus, perm_ok: Bool}

type FileState is Data:
  FsAbsent{}
  FsOld{}
  FsNew{}

def git_allows_export(git: GitStatus, force: Bool) -> Bool:
  match git:
    case GitIgnored{}:
      True{}
    case GitUntracked{}:
      force
    case GitTracked{}:
      False{}
    case GitUnknown{}:
      force
    case NotARepo{}:
      force

def can_export_when_valid(target: TargetKind, force: Bool) -> Bool:
  match target:
    case StdoutTtyOrPipe{}:
      True{}
    case StdoutRegularFile{}:
      False{}
    case FileTarget{True{}, _, _, _}:
      False{}
    case FileTarget{False{}, True{}, _, _}:
      False{}
    case FileTarget{False{}, False{}, _, False{}}:
      False{}
    case FileTarget{False{}, False{}, git, True{}}:
      git_allows_export(git, force)

def can_export_target(plat: Platform, target: TargetKind, schema_valid: Bool, force: Bool) -> Bool:
  match schema_valid:
    case False{}:
      False{}
    case True{}:
      can_export_when_valid(target, force)

def apply_export_state(state: FileState, allowed: Bool) -> FileState:
  match allowed:
    case True{}:
      FsNew{}
    case False{}:
      state

def export_step(state: FileState, plat: Platform, target: TargetKind, schema_valid: Bool, force: Bool) -> FileState:
  apply_export_state(state, can_export_target(plat, target, schema_valid, force))

# --- 6. VS Code Scaffold Non-Interference & Shared Env Merge ---

def scaffold_vscode(has_schema: Bool, _secret_tag: Nat) -> Bool:
  has_schema

def resolve_env_value(vault_val: Maybe<&2, String>, default_val: Maybe<&2, String>) -> Maybe<&2, String>:
  match vault_val:
    case Some{v}:
      Some{v}
    case None{}:
      default_val

# --- 7. JDBC & MongoDB Schema Isolation ---

type SchemaKind is Data:
  SkString{}
  SkUrl{}
  SkJdbc{}
  SkMongodb{}
  SkPort{}

type UrlScheme is Data:
  Http{}
  Https{}
  Jdbc{}
  MongoStd{}
  MongoSrv{}
  Other{}

def is_jdbc_scheme(s: UrlScheme) -> Bool:
  match s:
    case Jdbc{}:
      True{}
    case _:
      False{}

def is_mongo_scheme(s: UrlScheme) -> Bool:
  match s:
    case MongoStd{}:
      True{}
    case MongoSrv{}:
      True{}
    case _:
      False{}

def valid_url_scheme(kind: SchemaKind, scheme: UrlScheme) -> Bool:
  match kind scheme:
    case SkUrl{} Http{}:
      True{}
    case SkUrl{} Https{}:
      True{}
    case SkUrl{} _:
      False{}
    case SkJdbc{} Jdbc{}:
      True{}
    case SkJdbc{} _:
      False{}
    case SkMongodb{} MongoStd{}:
      True{}
    case SkMongodb{} MongoSrv{}:
      True{}
    case SkMongodb{} _:
      False{}
    case SkString{} _:
      True{}
    case SkPort{} _:
      False{}

# Structural MongoDB URI validation model:
# requires non-empty host, zero whitespace, and for mongodb+srv:// no port or multi-host list.
def is_valid_mongo_parts(is_srv: Bool, has_host: Bool, has_ws: Bool, srv_has_port_or_multi: Bool) -> Bool:
  match is_srv has_host has_ws srv_has_port_or_multi:
    case _ False{} _ _:
      False{}
    case _ True{} True{} _:
      False{}
    case True{} True{} False{} True{}:
      False{}
    case True{} True{} False{} False{}:
      True{}
    case False{} True{} False{} _:
      True{}

# --- 8. Parallel Monoid Trees (Bool, Ordered Error Lists, Ancestor Markers) ---

type CheckTree is Data:
  Leaf{ok: Bool}
  Node{left: CheckTree, right: CheckTree}

def check_tree_par(t: CheckTree) -> Bool:
  match t:
    case Leaf{ok}:
      ok
    case Node{left, right}:
      l r = check_tree_par(left) check_tree_par(right)
      Bool.and(l, r)

def check_tree_seq(t: CheckTree) -> Bool:
  match t:
    case Leaf{ok}:
      ok
    case Node{left, right}:
      Bool.and(check_tree_seq(left), check_tree_seq(right))

def flatten_checks(t: CheckTree) -> List<&2, Bool>:
  match t:
    case Leaf{ok}:
      [ok]
    case Node{left, right}:
      fl fr = flatten_checks(left) flatten_checks(right)
      List.append(&2, Bool, fl, fr)

def check_list(xs: List<&2, Bool>) -> Bool:
  match xs:
    case Nil{}:
      True{}
    case h <> rest:
      Bool.and(h, check_list(rest))

# Ordered validation error list tree (preserves validator.rs ordering under parallel map-reduce).
type ErrorTree is Data:
  ErrLeaf{errs: List<&2, Nat>}
  ErrNode{left: ErrorTree, right: ErrorTree}

def eval_errors_par(t: ErrorTree) -> List<&2, Nat>:
  match t:
    case ErrLeaf{errs}:
      errs
    case ErrNode{left, right}:
      l r = eval_errors_par(left) eval_errors_par(right)
      List.append(&2, Nat, l, r)

def flatten_errors(t: ErrorTree) -> List<&2, List<&2, Nat>>:
  match t:
    case ErrLeaf{errs}:
      [errs]
    case ErrNode{left, right}:
      fl fr = flatten_errors(left) flatten_errors(right)
      List.append(&2, List<&2, Nat>, fl, fr)

def concat_errors(xs: List<&2, List<&2, Nat>>) -> List<&2, Nat>:
  match xs:
    case Nil{}:
      Nil{}
    case h <> rest:
      List.append(&2, Nat, h, concat_errors(rest))

# Ordered ancestor marker tree (leftmost-wins monoid for parallel directory scan).
type MarkerTree is Data:
  MkLeaf{hit: Maybe<&2, Nat>}
  MkNode{left: MarkerTree, right: MarkerTree}

def detect_marker_par(t: MarkerTree) -> Maybe<&2, Nat>:
  match t:
    case MkLeaf{hit}:
      hit
    case MkNode{left, right}:
      l r = detect_marker_par(left) detect_marker_par(right)
      pick_first_some(l, r)

def flatten_markers(t: MarkerTree) -> List<&2, Maybe<&2, Nat>>:
  match t:
    case MkLeaf{hit}:
      [hit]
    case MkNode{left, right}:
      fl fr = flatten_markers(left) flatten_markers(right)
      List.append(&2, Maybe<&2, Nat>, fl, fr)

def detect_marker_list(xs: List<&2, Maybe<&2, Nat>>) -> Maybe<&2, Nat>:
  match xs:
    case Nil{}:
      None{}
    case h <> rest:
      pick_first_some(h, detect_marker_list(rest))
