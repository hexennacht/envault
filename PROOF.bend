import Base
import ./envault_java.bend as EJ
import ./LAWS.bend as Laws

# --- Helper lemmas ---

def nat_ge_zero(k: Nat) -> {Nat.is_ge(k, 0n) == True{} : Bool}:
  match k:
    case 0n:
      {==}
    case 1n+p:
      {==}

def bool_disc(b: Bool) -> Type:
  match b:
    case True{}:
      Unit
    case False{}:
      Empty

def absurd(-A: Type, e: Empty) -> A:
  match e:

def cmp_ge_step(v: Nat, n: Nat, ok: {Nat.is_ge(v, n) == True{} : Bool}) -> {Nat.is_ge(1n+v, n) == True{} : Bool}:
  match v n:
    case _ 0n:
      {==}
    case 0n 1n+np:
      sym_ok = Equal.sym(Bool, False{}, True{}, ok)
      empty : Empty = %sym_ok : {bool_disc(_) : Type}; Unit{}
      absurd({Nat.is_ge(1n, 1n+np) == True{} : Bool}, empty)
    case 1n+vp 1n+np:
      cmp_ge_step(vp, np, ok)

def lt_implies_not_ge(v: Nat, n: Nat, lt: {Nat.is_lt(v, n) == True{} : Bool}) -> {Nat.is_ge(v, n) == False{} : Bool}:
  match v n:
    case 0n 0n:
      sym_lt = Equal.sym(Bool, False{}, True{}, lt)
      empty : Empty = %sym_lt : {bool_disc(_) : Type}; Unit{}
      absurd({Nat.is_ge(0n, 0n) == False{} : Bool}, empty)
    case 0n 1n+np:
      {==}
    case 1n+vp 0n:
      sym_lt = Equal.sym(Bool, False{}, True{}, lt)
      empty : Empty = %sym_lt : {bool_disc(_) : Type}; Unit{}
      absurd({Nat.is_ge(1n+vp, 0n) == False{} : Bool}, empty)
    case 1n+vp 1n+np:
      lt_implies_not_ge(vp, np, lt)

# --- L1 Proofs ---

def Laws.envault_ancestor_wins(nearest_id, anc_id, rest):
  {==}

def Laws.detect_closest_build_when_no_envault(nearest_id, anc_id, rest):
  {==}

# --- L2 Proofs ---

def Laws.guard_normalize_invariant(p):
  {==}

def Laws.resources_dotdot_blocked():
  {==}

def Laws.build_outputs_blocked():
  {==}

# --- L3 Proofs ---

def Laws.digit_start_key_rejected(rest):
  {==}

def Laws.bad_char_key_rejected(k, rest):
  match k:
    case EJ.KcAlpha{}:
      {==}
    case EJ.KcDigit{}:
      {==}
    case EJ.KcUnderscore{}:
      {==}
    case EJ.KcBad{}:
      {==}

def Laws.newline_val_rejected(rest):
  {==}

def maybe_val_disc(m: Maybe<&2, List<&2, EJ.ValChar>>) -> Type:
  match m:
    case Some{_}:
      Unit
    case None{}:
      Empty

def unwrap_or_nil(m: Maybe<&2, List<&2, EJ.ValChar>>) -> List<&2, EJ.ValChar>:
  match m:
    case Some{x}:
      x
    case None{}:
      Nil{}

def unwrap_some_eq(+a: List<&2, EJ.ValChar>, +b: List<&2, EJ.ValChar>, e: {Some{a} == Some{b} : Maybe<&2, List<&2, EJ.ValChar>>}) -> {a == b : List<&2, EJ.ValChar>}:
  Equal.cong(Maybe<&2, List<&2, EJ.ValChar>>, List<&2, EJ.ValChar>,
    unwrap_or_nil,
    Some{a}, Some{b}, e)

def env_val_roundtrip_helper(+vs: List<&2, EJ.ValChar>, +enc: List<&2, EJ.ValChar>, +b: Bool, hb: {EJ.has_newline(vs) == b : Bool}, ok: {EJ.wrap_if_no_newline(vs, b) == Some{enc} : Maybe<&2, List<&2, EJ.ValChar>>}) -> {EJ.parse_env_val(enc) == Some{vs} : Maybe<&2, List<&2, EJ.ValChar>>}:
  match b:
    case True{}:
      sym_ok = Equal.sym(Maybe<&2, List<&2, EJ.ValChar>>, None{}, Some{enc}, ok)
      empty : Empty = %sym_ok : {maybe_val_disc(_) : Type}; Unit{}
      absurd({EJ.parse_env_val(enc) == Some{vs} : Maybe<&2, List<&2, EJ.ValChar>>}, empty)
    case False{}:
      +eq_vs = unwrap_some_eq(vs, enc, ok)
      eq_enc = Equal.sym(List<&2, EJ.ValChar>, vs, enc, eq_vs)
      eq_hn : {EJ.has_newline(enc) == False{} : Bool} = %eq_vs : {EJ.has_newline(_) == False{} : Bool}; hb
      Equal.trans(Maybe<&2, List<&2, EJ.ValChar>>,
        EJ.wrap_if_no_newline(enc, EJ.has_newline(enc)),
        Some{enc},
        Some{vs},
        Equal.cong(Bool, Maybe<&2, List<&2, EJ.ValChar>>, f => EJ.wrap_if_no_newline(enc, f), EJ.has_newline(enc), False{}, eq_hn),
        Equal.cong(List<&2, EJ.ValChar>, Maybe<&2, List<&2, EJ.ValChar>>, x => Some{x}, enc, vs, eq_enc))

def Laws.env_val_roundtrip(vs, enc, ok):
  env_val_roundtrip_helper(vs, enc, EJ.has_newline(vs), {==}, ok)

# --- L4 Proofs ---

def Laws.scaffold_noninterference(has_schema, s1, s2):
  {==}

# --- L5 Proofs ---

def Laws.vault_overrides_default(v, d):
  {==}

def Laws.default_used_when_vault_absent(d):
  {==}

# --- L6 / L7 / L8 Proofs ---

def Laws.force_never_overrides_invalid_schema(p, t, st, f):
  {==}

def Laws.force_never_overrides_symlink(p, b, g, perm, v, f):
  match v:
    case True{}:
      {==}
    case False{}:
      {==}

def Laws.force_never_overrides_blocked_dir(p, s, g, perm, v, f):
  match s v:
    case _ False{}:
      {==}
    case True{} True{}:
      {==}
    case False{} True{}:
      {==}

def Laws.force_never_overrides_tracked(p, s, b, perm, v, f):
  match s b perm v:
    case _ _ _ False{}:
      {==}
    case True{} _ _ True{}:
      {==}
    case False{} True{} _ True{}:
      {==}
    case False{} False{} False{} True{}:
      {==}
    case False{} False{} True{} True{}:
      {==}

def Laws.stdout_regular_file_refused(p, v, f):
  match v:
    case True{}:
      {==}
    case False{}:
      {==}

def Laws.perm_required_all_platforms(p, s, b, g, v, f):
  match s b v:
    case _ _ False{}:
      {==}
    case True{} _ True{}:
      {==}
    case False{} True{} True{}:
      {==}
    case False{} False{} True{}:
      {==}

# --- L9 Proofs ---

def Laws.java17_project_accepted():
  {==}

def Laws.java_below_17_rejected(v, lt):
  lt_implies_not_ge(v, 17n, lt)

def Laws.java17_plus_project_accepted(k):
  nat_ge_zero(k)

def Laws.java_project_monotone(v, ok):
  cmp_ge_step(v, 17n, ok)

def Laws.jdbc_accepts_only_jdbc(scheme):
  match scheme:
    case EJ.Http{}:
      {==}
    case EJ.Https{}:
      {==}
    case EJ.Jdbc{}:
      {==}
    case EJ.MongoStd{}:
      {==}
    case EJ.MongoSrv{}:
      {==}
    case EJ.Other{}:
      {==}

def Laws.url_rejects_jdbc():
  {==}

def Laws.mongodb_accepts_only_mongo_schemes(scheme):
  match scheme:
    case EJ.Http{}:
      {==}
    case EJ.Https{}:
      {==}
    case EJ.Jdbc{}:
      {==}
    case EJ.MongoStd{}:
      {==}
    case EJ.MongoSrv{}:
      {==}
    case EJ.Other{}:
      {==}

def Laws.url_and_jdbc_reject_mongodb():
  {==}

def Laws.mongodb_requires_host(is_srv, has_ws, srv_bad):
  match is_srv:
    case False{}:
      {==}
    case True{}:
      {==}

def Laws.mongodb_rejects_whitespace(is_srv, has_host, srv_bad):
  match is_srv has_host:
    case False{} False{}:
      {==}
    case False{} True{}:
      {==}
    case True{} False{}:
      {==}
    case True{} True{}:
      {==}

def Laws.mongodb_srv_rejects_port_or_multi(has_host, has_ws):
  match has_host has_ws:
    case False{} _:
      {==}
    case True{} True{}:
      {==}
    case True{} False{}:
      {==}

# --- L10 Proofs (Monoid Tree Folds) ---

# Instance 1: Bool AND monoid
def Laws.parallel_checks_match_sequential(t):
  match t:
    case EJ.Leaf{ok}:
      {==}
    case EJ.Node{left, right}:
      %Laws.parallel_checks_match_sequential(left) : {Bool.and(EJ.check_tree_par(left), EJ.check_tree_par(right)) == Bool.and(_, EJ.check_tree_seq(right)) : Bool}
      %Laws.parallel_checks_match_sequential(right) : {Bool.and(EJ.check_tree_par(left), EJ.check_tree_par(right)) == Bool.and(EJ.check_tree_par(left), _) : Bool}
      {==}

def bool_and_assoc(+a: Bool, +b: Bool, +c: Bool) -> {Bool.and(Bool.and(a, b), c) == Bool.and(a, Bool.and(b, c)) : Bool}:
  match a:
    case False{}:
      {==}
    case True{}:
      {==}

def check_list_append(xs: List<&2, Bool>, +ys: List<&2, Bool>) -> {EJ.check_list(List.append(&2, Bool, xs, ys)) == Bool.and(EJ.check_list(xs), EJ.check_list(ys)) : Bool}:
  match xs:
    case Nil{}:
      {==}
    case +h <> +t:
      step1 = Equal.cong(Bool, Bool, x => Bool.and(h, x),
        EJ.check_list(List.append(&2, Bool, t, ys)),
        Bool.and(EJ.check_list(t), EJ.check_list(ys)),
        check_list_append(t, ys))
      step2 = Equal.sym(Bool,
        Bool.and(Bool.and(h, EJ.check_list(t)), EJ.check_list(ys)),
        Bool.and(h, Bool.and(EJ.check_list(t), EJ.check_list(ys))),
        bool_and_assoc(h, EJ.check_list(t), EJ.check_list(ys)))
      Equal.trans(Bool,
        Bool.and(h, EJ.check_list(List.append(&2, Bool, t, ys))),
        Bool.and(h, Bool.and(EJ.check_list(t), EJ.check_list(ys))),
        Bool.and(Bool.and(h, EJ.check_list(t)), EJ.check_list(ys)),
        step1, step2)

def seq_matches_list(t: EJ.CheckTree) -> {EJ.check_tree_seq(t) == EJ.check_list(EJ.flatten_checks(t)) : Bool}:
  match t:
    case EJ.Leaf{+ok}:
      match ok:
        case False{}:
          {==}
        case True{}:
          {==}
    case EJ.Node{+left, +right}:
      step1 = Equal.cong(Bool, Bool, x => Bool.and(x, EJ.check_tree_seq(right)),
        EJ.check_tree_seq(left),
        EJ.check_list(EJ.flatten_checks(left)),
        seq_matches_list(left))
      step2 = Equal.cong(Bool, Bool, y => Bool.and(EJ.check_list(EJ.flatten_checks(left)), y),
        EJ.check_tree_seq(right),
        EJ.check_list(EJ.flatten_checks(right)),
        seq_matches_list(right))
      step12 = Equal.trans(Bool,
        Bool.and(EJ.check_tree_seq(left), EJ.check_tree_seq(right)),
        Bool.and(EJ.check_list(EJ.flatten_checks(left)), EJ.check_tree_seq(right)),
        Bool.and(EJ.check_list(EJ.flatten_checks(left)), EJ.check_list(EJ.flatten_checks(right))),
        step1, step2)
      step3 = Equal.sym(Bool,
        EJ.check_list(List.append(&2, Bool, EJ.flatten_checks(left), EJ.flatten_checks(right))),
        Bool.and(EJ.check_list(EJ.flatten_checks(left)), EJ.check_list(EJ.flatten_checks(right))),
        check_list_append(EJ.flatten_checks(left), EJ.flatten_checks(right)))
      Equal.trans(Bool,
        Bool.and(EJ.check_tree_seq(left), EJ.check_tree_seq(right)),
        Bool.and(EJ.check_list(EJ.flatten_checks(left)), EJ.check_list(EJ.flatten_checks(right))),
        EJ.check_list(List.append(&2, Bool, EJ.flatten_checks(left), EJ.flatten_checks(right))),
        step12, step3)

def Laws.parallel_checks_match_list(t):
  match t:
    case EJ.Leaf{+ok}:
      match ok:
        case False{}:
          {==}
        case True{}:
          {==}
    case EJ.Node{+left, +right}:
      Equal.trans(Bool,
        EJ.check_tree_par(EJ.Node{left, right}),
        EJ.check_tree_seq(EJ.Node{left, right}),
        EJ.check_list(EJ.flatten_checks(EJ.Node{left, right})),
        Laws.parallel_checks_match_sequential(EJ.Node{left, right}),
        seq_matches_list(EJ.Node{left, right}))

# Instance 2: Ordered error list monoid
def list_append_assoc(a, -A: Kind(a), xs: List<a, A>, ys: List<a, A>, zs: List<a, A>) -> {List.append(a, A, List.append(a, A, xs, ys), zs) == List.append(a, A, xs, List.append(a, A, ys, zs)) : List<a, A>}:
  match xs:
    case Nil{}:
      {==}
    case h <> t:
      Equal.cong(List<a, A>, List<a, A>, rest => h <> rest,
        List.append(a, A, List.append(a, A, t, ys), zs),
        List.append(a, A, t, List.append(a, A, ys, zs)),
        list_append_assoc(a, A, t, ys, zs))

def list_append_nil(a, -A: Kind(a), xs: List<a, A>) -> {List.append(a, A, xs, Nil{}) == xs : List<a, A>}:
  match xs:
    case Nil{}:
      {==}
    case h <> t:
      Equal.cong(List<a, A>, List<a, A>, rest => h <> rest,
        List.append(a, A, t, Nil{}), t,
        list_append_nil(a, A, t))

def concat_errors_append(xs: List<&2, List<&2, Nat>>, +ys: List<&2, List<&2, Nat>>) -> {EJ.concat_errors(List.append(&2, List<&2, Nat>, xs, ys)) == List.append(&2, Nat, EJ.concat_errors(xs), EJ.concat_errors(ys)) : List<&2, Nat>}:
  match xs:
    case Nil{}:
      {==}
    case +h <> +t:
      step1 = Equal.cong(List<&2, Nat>, List<&2, Nat>, rest => List.append(&2, Nat, h, rest),
        EJ.concat_errors(List.append(&2, List<&2, Nat>, t, ys)),
        List.append(&2, Nat, EJ.concat_errors(t), EJ.concat_errors(ys)),
        concat_errors_append(t, ys))
      step2 = Equal.sym(List<&2, Nat>,
        List.append(&2, Nat, List.append(&2, Nat, h, EJ.concat_errors(t)), EJ.concat_errors(ys)),
        List.append(&2, Nat, h, List.append(&2, Nat, EJ.concat_errors(t), EJ.concat_errors(ys))),
        list_append_assoc(&2, Nat, h, EJ.concat_errors(t), EJ.concat_errors(ys)))
      Equal.trans(List<&2, Nat>,
        List.append(&2, Nat, h, EJ.concat_errors(List.append(&2, List<&2, Nat>, t, ys))),
        List.append(&2, Nat, h, List.append(&2, Nat, EJ.concat_errors(t), EJ.concat_errors(ys))),
        List.append(&2, Nat, List.append(&2, Nat, h, EJ.concat_errors(t)), EJ.concat_errors(ys)),
        step1, step2)

def Laws.parallel_errors_preserve_order(t):
  match t:
    case EJ.ErrLeaf{+errs}:
      Equal.sym(List<&2, Nat>,
        List.append(&2, Nat, errs, Nil{}),
        errs,
        list_append_nil(&2, Nat, errs))
    case EJ.ErrNode{+left, +right}:
      step1 = Equal.cong(List<&2, Nat>, List<&2, Nat>, x => List.append(&2, Nat, x, EJ.eval_errors_par(right)),
        EJ.eval_errors_par(left),
        EJ.concat_errors(EJ.flatten_errors(left)),
        Laws.parallel_errors_preserve_order(left))
      step2 = Equal.cong(List<&2, Nat>, List<&2, Nat>, y => List.append(&2, Nat, EJ.concat_errors(EJ.flatten_errors(left)), y),
        EJ.eval_errors_par(right),
        EJ.concat_errors(EJ.flatten_errors(right)),
        Laws.parallel_errors_preserve_order(right))
      step12 = Equal.trans(List<&2, Nat>,
        List.append(&2, Nat, EJ.eval_errors_par(left), EJ.eval_errors_par(right)),
        List.append(&2, Nat, EJ.concat_errors(EJ.flatten_errors(left)), EJ.eval_errors_par(right)),
        List.append(&2, Nat, EJ.concat_errors(EJ.flatten_errors(left)), EJ.concat_errors(EJ.flatten_errors(right))),
        step1, step2)
      step3 = Equal.sym(List<&2, Nat>,
        EJ.concat_errors(List.append(&2, List<&2, Nat>, EJ.flatten_errors(left), EJ.flatten_errors(right))),
        List.append(&2, Nat, EJ.concat_errors(EJ.flatten_errors(left)), EJ.concat_errors(EJ.flatten_errors(right))),
        concat_errors_append(EJ.flatten_errors(left), EJ.flatten_errors(right)))
      Equal.trans(List<&2, Nat>,
        List.append(&2, Nat, EJ.eval_errors_par(left), EJ.eval_errors_par(right)),
        List.append(&2, Nat, EJ.concat_errors(EJ.flatten_errors(left)), EJ.concat_errors(EJ.flatten_errors(right))),
        EJ.concat_errors(List.append(&2, List<&2, Nat>, EJ.flatten_errors(left), EJ.flatten_errors(right))),
        step12, step3)

# Instance 3: Closest-ancestor marker monoid (leftmost-Some)
def pick_first_assoc(a: Maybe<&2, Nat>, b: Maybe<&2, Nat>, c: Maybe<&2, Nat>) -> {EJ.pick_first_some(EJ.pick_first_some(a, b), c) == EJ.pick_first_some(a, EJ.pick_first_some(b, c)) : Maybe<&2, Nat>}:
  match a:
    case Some{_}:
      {==}
    case None{}:
      {==}

def pick_first_none(a: Maybe<&2, Nat>) -> {EJ.pick_first_some(a, None{}) == a : Maybe<&2, Nat>}:
  match a:
    case Some{_}:
      {==}
    case None{}:
      {==}

def detect_marker_list_append(xs: List<&2, Maybe<&2, Nat>>, +ys: List<&2, Maybe<&2, Nat>>) -> {EJ.detect_marker_list(List.append(&2, Maybe<&2, Nat>, xs, ys)) == EJ.pick_first_some(EJ.detect_marker_list(xs), EJ.detect_marker_list(ys)) : Maybe<&2, Nat>}:
  match xs:
    case Nil{}:
      {==}
    case +h <> +t:
      step1 = Equal.cong(Maybe<&2, Nat>, Maybe<&2, Nat>, rest => EJ.pick_first_some(h, rest),
        EJ.detect_marker_list(List.append(&2, Maybe<&2, Nat>, t, ys)),
        EJ.pick_first_some(EJ.detect_marker_list(t), EJ.detect_marker_list(ys)),
        detect_marker_list_append(t, ys))
      step2 = Equal.sym(Maybe<&2, Nat>,
        EJ.pick_first_some(EJ.pick_first_some(h, EJ.detect_marker_list(t)), EJ.detect_marker_list(ys)),
        EJ.pick_first_some(h, EJ.pick_first_some(EJ.detect_marker_list(t), EJ.detect_marker_list(ys))),
        pick_first_assoc(h, EJ.detect_marker_list(t), EJ.detect_marker_list(ys)))
      Equal.trans(Maybe<&2, Nat>,
        EJ.pick_first_some(h, EJ.detect_marker_list(List.append(&2, Maybe<&2, Nat>, t, ys))),
        EJ.pick_first_some(h, EJ.pick_first_some(EJ.detect_marker_list(t), EJ.detect_marker_list(ys))),
        EJ.pick_first_some(EJ.pick_first_some(h, EJ.detect_marker_list(t)), EJ.detect_marker_list(ys)),
        step1, step2)

def Laws.parallel_markers_preserve_closest(t):
  match t:
    case EJ.MkLeaf{+hit}:
      Equal.sym(Maybe<&2, Nat>,
        EJ.pick_first_some(hit, None{}),
        hit,
        pick_first_none(hit))
    case EJ.MkNode{+left, +right}:
      step1 = Equal.cong(Maybe<&2, Nat>, Maybe<&2, Nat>, x => EJ.pick_first_some(x, EJ.detect_marker_par(right)),
        EJ.detect_marker_par(left),
        EJ.detect_marker_list(EJ.flatten_markers(left)),
        Laws.parallel_markers_preserve_closest(left))
      step2 = Equal.cong(Maybe<&2, Nat>, Maybe<&2, Nat>, y => EJ.pick_first_some(EJ.detect_marker_list(EJ.flatten_markers(left)), y),
        EJ.detect_marker_par(right),
        EJ.detect_marker_list(EJ.flatten_markers(right)),
        Laws.parallel_markers_preserve_closest(right))
      step12 = Equal.trans(Maybe<&2, Nat>,
        EJ.pick_first_some(EJ.detect_marker_par(left), EJ.detect_marker_par(right)),
        EJ.pick_first_some(EJ.detect_marker_list(EJ.flatten_markers(left)), EJ.detect_marker_par(right)),
        EJ.pick_first_some(EJ.detect_marker_list(EJ.flatten_markers(left)), EJ.detect_marker_list(EJ.flatten_markers(right))),
        step1, step2)
      step3 = Equal.sym(Maybe<&2, Nat>,
        EJ.detect_marker_list(List.append(&2, Maybe<&2, Nat>, EJ.flatten_markers(left), EJ.flatten_markers(right))),
        EJ.pick_first_some(EJ.detect_marker_list(EJ.flatten_markers(left)), EJ.detect_marker_list(EJ.flatten_markers(right))),
        detect_marker_list_append(EJ.flatten_markers(left), EJ.flatten_markers(right)))
      Equal.trans(Maybe<&2, Nat>,
        EJ.pick_first_some(EJ.detect_marker_par(left), EJ.detect_marker_par(right)),
        EJ.pick_first_some(EJ.detect_marker_list(EJ.flatten_markers(left)), EJ.detect_marker_list(EJ.flatten_markers(right))),
        EJ.detect_marker_list(List.append(&2, Maybe<&2, Nat>, EJ.flatten_markers(left), EJ.flatten_markers(right))),
        step12, step3)
