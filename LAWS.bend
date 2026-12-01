import Base
import ./envault_java.bend as EJ

# Formal laws for envault Java 17+/21+ + Visual Studio Code integration.
# Every law here corresponds to a concrete invariant enforced by Rust tests.

# --- L1: Two-pass project detection ---

# Ancestor .envault beats a nearer build marker.
law envault_ancestor_wins:
  for nearest_id: Nat
  for anc_id: Nat
  for rest: List<&2, EJ.DirMarkers>
  {EJ.detect_two_pass(
    EJ.DirMarkers{nearest_id, False{}, True{}}
    <> EJ.DirMarkers{anc_id, True{}, False{}}
    <> rest
  ) == Some{anc_id} : Maybe<&2, Nat>}

# When no ancestor has .envault, detection falls back to closest build marker.
law detect_closest_build_when_no_envault:
  for nearest_id: Nat
  for anc_id: Nat
  for rest: List<&2, EJ.DirMarkers>
  {EJ.detect_two_pass(
    EJ.DirMarkers{nearest_id, False{}, True{}}
    <> EJ.DirMarkers{anc_id, False{}, True{}}
    <> rest
  ) == EJ.detect_two_pass(
    EJ.DirMarkers{nearest_id, False{}, True{}}
    <> rest
  ) : Maybe<&2, Nat>}

# --- L2: Path normalization and resource/build output guards ---

# Path guard is invariant under normalization.
law guard_normalize_invariant:
  for p: List<&2, EJ.Segment>
  {EJ.is_blocked_path(p) == EJ.is_blocked_clean(EJ.normalize_path(p)) : Bool}

# Traversal via '..' into src/{main,test,custom}/resources is still blocked.
law resources_dotdot_blocked:
  {(
    EJ.is_blocked_path([EJ.SegOther{}, EJ.SegDotDot{}, EJ.SegSrc{}, EJ.SegMain{}, EJ.SegResources{}, EJ.SegOther{}]),
    EJ.is_blocked_path([EJ.SegOther{}, EJ.SegDotDot{}, EJ.SegSrc{}, EJ.SegTest{}, EJ.SegResources{}, EJ.SegOther{}]),
    EJ.is_blocked_path([EJ.SegOther{}, EJ.SegDotDot{}, EJ.SegSrc{}, EJ.SegOther{}, EJ.SegResources{}, EJ.SegOther{}])
  ) == (True{}, True{}, True{}) : Bool & Bool & Bool}

# Build output directories are unconditionally blocked.
law build_outputs_blocked:
  {(
    EJ.is_blocked_path([EJ.SegTarget{}, EJ.SegOther{}]),
    EJ.is_blocked_path([EJ.SegBuild{}, EJ.SegOther{}]),
    EJ.is_blocked_path([EJ.SegOut{}, EJ.SegOther{}]),
    EJ.is_blocked_path([EJ.SegBin{}, EJ.SegOther{}])
  ) == (True{}, True{}, True{}, True{}) : Bool & Bool & Bool & Bool}

# --- L3: Key charset & .env escaping round-trip ---

law digit_start_key_rejected:
  for rest: List<&2, EJ.KeyChar>
  {EJ.is_valid_env_key(EJ.KcDigit{} <> rest) == False{} : Bool}

law bad_char_key_rejected:
  for k: EJ.KeyChar
  for rest: List<&2, EJ.KeyChar>
  {EJ.is_valid_env_key(k <> EJ.KcBad{} <> rest) == False{} : Bool}

law newline_val_rejected:
  for rest: List<&2, EJ.ValChar>
  {EJ.serialize_env_val(EJ.VcNewline{} <> rest) == None{} : Maybe<&2, List<&2, EJ.ValChar>>}

law env_val_roundtrip:
  for +vs: List<&2, EJ.ValChar>
  for enc: List<&2, EJ.ValChar>
  for ok: {EJ.serialize_env_val(vs) == Some{enc} : Maybe<&2, List<&2, EJ.ValChar>>}
  {EJ.parse_env_val(enc) == Some{vs} : Maybe<&2, List<&2, EJ.ValChar>>}

# --- L4: Scaffold non-interference ---

law scaffold_noninterference:
  for has_schema: Bool
  for s1: Nat
  for s2: Nat
  {EJ.scaffold_vscode(has_schema, s1) == EJ.scaffold_vscode(has_schema, s2) : Bool}

# --- L5: Shared env merge semantics ---

law vault_overrides_default:
  for +v: String
  for d: Maybe<&2, String>
  {EJ.resolve_env_value(Some{v}, d) == Some{v} : Maybe<&2, String>}

law default_used_when_vault_absent:
  for d: Maybe<&2, String>
  {EJ.resolve_env_value(None{}, d) == d : Maybe<&2, String>}

# --- L6 / L7 / L8: Atomic validation gate, non-bypassable guards, stdout redirect, permissions ---

law force_never_overrides_invalid_schema:
  for p: EJ.Platform
  for t: EJ.TargetKind
  for st: EJ.FileState
  for f: Bool
  {EJ.export_step(st, p, t, False{}, f) == st : EJ.FileState}

law force_never_overrides_symlink:
  for p: EJ.Platform
  for b: Bool
  for g: EJ.GitStatus
  for perm: Bool
  for v: Bool
  for f: Bool
  {EJ.can_export_target(p, EJ.FileTarget{True{}, b, g, perm}, v, f) == False{} : Bool}

law force_never_overrides_blocked_dir:
  for p: EJ.Platform
  for s: Bool
  for g: EJ.GitStatus
  for perm: Bool
  for v: Bool
  for f: Bool
  {EJ.can_export_target(p, EJ.FileTarget{s, True{}, g, perm}, v, f) == False{} : Bool}

law force_never_overrides_tracked:
  for p: EJ.Platform
  for s: Bool
  for b: Bool
  for perm: Bool
  for v: Bool
  for f: Bool
  {EJ.can_export_target(p, EJ.FileTarget{s, b, EJ.GitTracked{}, perm}, v, f) == False{} : Bool}

law stdout_regular_file_refused:
  for p: EJ.Platform
  for v: Bool
  for f: Bool
  {EJ.can_export_target(p, EJ.StdoutRegularFile{}, v, f) == False{} : Bool}

law perm_required_all_platforms:
  for p: EJ.Platform
  for s: Bool
  for b: Bool
  for g: EJ.GitStatus
  for v: Bool
  for f: Bool
  {EJ.can_export_target(p, EJ.FileTarget{s, b, g, False{}}, v, f) == False{} : Bool}

# --- L9: Advisory Java 17+ version bounds & JDBC schema isolation ---

law java17_project_accepted:
  {EJ.is_java_project_supported(17n) == True{} : Bool}

law java_below_17_rejected:
  for v: Nat
  for lt: {Nat.is_lt(v, 17n) == True{} : Bool}
  {EJ.is_java_project_supported(v) == False{} : Bool}

law java17_plus_project_accepted:
  for k: Nat
  {EJ.is_java_project_supported(Nat.add(17n, k)) == True{} : Bool}

law java_project_monotone:
  for v: Nat
  for ok: {EJ.is_java_project_supported(v) == True{} : Bool}
  {EJ.is_java_project_supported(1n+v) == True{} : Bool}

law jdbc_accepts_only_jdbc:
  for scheme: EJ.UrlScheme
  {EJ.valid_url_scheme(EJ.SkJdbc{}, scheme) == EJ.is_jdbc_scheme(scheme) : Bool}

law url_rejects_jdbc:
  {EJ.valid_url_scheme(EJ.SkUrl{}, EJ.Jdbc{}) == False{} : Bool}

law mongodb_accepts_only_mongo_schemes:
  for scheme: EJ.UrlScheme
  {EJ.valid_url_scheme(EJ.SkMongodb{}, scheme) == EJ.is_mongo_scheme(scheme) : Bool}

law url_and_jdbc_reject_mongodb:
  {(
    EJ.valid_url_scheme(EJ.SkUrl{}, EJ.MongoStd{}),
    EJ.valid_url_scheme(EJ.SkUrl{}, EJ.MongoSrv{}),
    EJ.valid_url_scheme(EJ.SkJdbc{}, EJ.MongoStd{}),
    EJ.valid_url_scheme(EJ.SkJdbc{}, EJ.MongoSrv{})
  ) == (False{}, False{}, False{}, False{}) : Bool & Bool & Bool & Bool}

law mongodb_requires_host:
  for is_srv: Bool
  for has_ws: Bool
  for srv_bad: Bool
  {EJ.is_valid_mongo_parts(is_srv, False{}, has_ws, srv_bad) == False{} : Bool}

law mongodb_rejects_whitespace:
  for is_srv: Bool
  for has_host: Bool
  for srv_bad: Bool
  {EJ.is_valid_mongo_parts(is_srv, has_host, True{}, srv_bad) == False{} : Bool}

law mongodb_srv_rejects_port_or_multi:
  for has_host: Bool
  for has_ws: Bool
  {EJ.is_valid_mongo_parts(True{}, has_host, has_ws, True{}) == False{} : Bool}

# --- L10: Parallel monoid folds preserve sequential order & semantics ---

law parallel_checks_match_sequential:
  for t: EJ.CheckTree
  {EJ.check_tree_par(t) == EJ.check_tree_seq(t) : Bool}

law parallel_checks_match_list:
  for t: EJ.CheckTree
  {EJ.check_tree_par(t) == EJ.check_list(EJ.flatten_checks(t)) : Bool}

law parallel_errors_preserve_order:
  for t: EJ.ErrorTree
  {EJ.eval_errors_par(t) == EJ.concat_errors(EJ.flatten_errors(t)) : List<&2, Nat>}

law parallel_markers_preserve_closest:
  for t: EJ.MarkerTree
  {EJ.detect_marker_par(t) == EJ.detect_marker_list(EJ.flatten_markers(t)) : Maybe<&2, Nat>}
