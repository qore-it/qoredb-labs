# Independent price, schedule-mask and field checks without remeasurement.
use std assert
use ./splice-audit-cover.nu [edits price scatter-sweep band-tree field-search]

const PLAN = "docs/research/splice-plan.json"
const PROTOCOL = "docs/research/splice-protocol.md"
const FIELDS = "docs/research/splice-fields.md"
const LIMIT = 13896
const BASE = 100000
const FLIGHTS = [0 250 1000 5000]

def digest [p:path] { open --raw $p | hash sha256 }
def load [p:path] { open --raw $p | from json }
def stage [data:path name:string] { load ($data | path join $name) }
def hex64 [s] { $s =~ '^[0-9a-f]{64}$' }
def iota [n:int] { 0..$n | each {|i| $i } }
def count-le [xs:list t:int] { $xs | where $it <= $t | length }
def popcount [mask:int] { $mask | format bits | split chars | where $it == '1' | length }

def spec-check [spec:record] {
    assert ($spec.schema == "qoredb-splice/study/v1") "splice plan schema"
    assert ($spec.task == {task:"qoredb.multi-pb", failure_family:"protected-edit-reuse"}) "splice task"
    assert ($spec.pages == [256 1024 4096 16384]) "page grid"
    assert ($spec.shapes == ["Dot" "Shift" "Scatter" "Block" "Fresh"]) "shape grid"
    assert ($spec.flights_ns == $FLIGHTS and $spec.probe_ns == 32000) "clocks"
    assert ($spec.generations == 32 and $spec.positions == 8 and $spec.bytes == $BASE) "scope"
    assert ($spec.limit_ns == $LIMIT and $spec.postage_ns == 160) "deadline and binding"
    assert ($spec.node_bytes == 64 and $spec.summary_bytes == 48) "tree fees"
    assert ($spec.header_bytes == 96 and $spec.command_bytes == 12 and $spec.needle == "aba") "encoding"
}

# One model.out row against the exact cover price.
def model-row [row:record] {
    let p = (price $BASE $row.page (edits $row.shape))
    for f in [page output_bytes literal_bytes opened_bytes inherited_bytes proof_bytes command_bytes
        body_hashed old_merges new_merges new_nodes base_index_bytes workspace_bytes site_ns zero_ns] {
        assert (($p | get $f) == ($row.price | get $f)) $"price field ($f) at ($row.page) ($row.shape)"
    }
    assert ($row.all_sites_ns == 3 * $p.site_ns) "three serial validations"
    assert ($row.index_per_site == $p.base_index_bytes) "resident index per site"
    assert ($row.image_copy_floor_ns == $BASE) "immediate full copy floor"
    let flight = if $p.zero_ns <= $LIMIT { $LIMIT - $p.zero_ns } else { null }
    assert ($row.max_flight_ns == $flight) "last affordable flight"
    assert ($row.projection.len == $p.output_bytes) "projected body length"
    assert ($row.projection.count <= $row.projection.len) "needle count bound"
    assert ((($row.projection | get head) | length) == 2) "head bytes"
    assert ((($row.projection | get tail) | length) == 2) "tail bytes"
    assert ((($row.projection | get hash) | length) == 32) "projected root"
    assert ((hex64 $row.body_sha256) and (hex64 $row.command_sha256) and (hex64 $row.proof_sha256)) "model digests"
    $p
}

def arm-counts [c:table key:string model_total:int obs_total:int] {
    {
        model:($c | where {|x| $x | get $"($key)_model"} | length)
        obs:($c | get $"($key)_obs" | math sum)
        model_total:$model_total obs_total:$obs_total
    }
}

def selectors [sched:record] {
    let original = $sched.rows | where not transfer
    $sched.flights_ns | enumerate | each {|flight|
        let rows = $sched.variants | enumerate | each {|e|
            let variants = $original | each {|r|$r.variants | get $e.index}
            let cap = $variants | each {|r|$r.limit.0} | math min
            let matched = $e.item.ns | enumerate | where index > 0 |
                where {|q|$q.item + $flight.item <= $cap} | get index
            let causal = $variants | each {|v|$v.fill | get $flight.index} | reduce {|mask,acc|$acc | bits and $mask}
            {shape:$e.item.shape page:$e.item.price.page generations:$matched n:($matched | length)
                causal:(popcount ($causal | bits shr 1))}
        }
        let fixed = $rows | group-by page --to-table | sort-by page | each {|g|
            {page:$g.page pass:($g.items.n | math sum) causal:($g.items.causal | math sum)}
        }
        let best = $rows | group-by shape --to-table | each {|g|
            {shape:$g.shape any:($g.items.generations | flatten | uniq | length) fixed:($g.items.n | math max)}
        }
        {flight:$flight.item labels:155 fixed:$fixed best:($fixed.pass | math max)
            by_shape:($best.fixed | math sum) oracle:($best.any | math sum)}
    }
}

export def hot [data:path] {
    let spec = (load $PLAN)
    spec-check $spec
    let plan = (digest $PLAN)
    let protocol = (digest $PROTOCOL)
    let model = (stage $data "model.out")
    let clock = (stage $data "chronology.json")
    let sched = (stage $data "schedule.out")
    let verified = (stage $data "verified.out")
    let clock_sha = (digest ($data | path join "chronology.json"))
    assert ($model.schema == "qoredb-splice/model/v1" and $model.plan_sha256 == $plan) "model binding"
    assert ($model.protocol_sha256 == $protocol and $model.qualification_evidence == false) "model claim"
    assert (($model.controls | length) == 18 and ($model.controls | uniq | length) == 18) "model controls"
    assert ($clock.schema == "qoredb-splice/probe/v1" and $clock.plan_sha256 == $plan) "clock binding"
    assert ($clock.protocol_sha256 == $protocol and $clock.qualification_evidence == false) "clock claim"
    assert ($sched.schema == "qoredb-splice/schedule/v1" and $sched.plan_sha256 == $plan) "schedule binding"
    assert ($sched.probe_sha256 == $clock_sha and $sched.qualification_evidence == false) "schedule binds the trial"
    assert ($sched.modes == ["Pipeline" "Mixed" "Turn"] and $sched.flights_ns == $FLIGHTS) "schedule arms"
    assert ($sched.boundaries == 112 * 20 * 3 and $sched.causal == 112 * 20 * 4 * 32) "declared counts"
    assert ($verified.schema == "qoredb-splice/verify/v1" and $verified.ok) "verified chronology"
    assert ($verified.probe_sha256 == $clock_sha and $verified.rows == 640) "verification binding"
    assert ($verified.timed == 620 and $verified.unique_cases == 160 and $verified.site_roots == 1920) "verification counts"
    assert ($verified.qualification_evidence == false) "verification claim"
    assert (($model.rows | length) == 20) "twenty models"
    for e in ($model.rows | enumerate) {
        assert ($e.item.page == ($spec.pages | get ($e.index // 5))) "model page order"
        assert ($e.item.shape == ($spec.shapes | get ($e.index mod 5))) "model shape order"
    }
    let prices = ($model.rows | each {|r| model-row $r })
    for shape in $spec.shapes {
        let family = ($model.rows | where shape == $shape)
        assert (($family | get body_sha256 | uniq | length) == 1) $"body independent of page ($shape)"
        assert (($family | get command_sha256 | uniq | length) == 1) $"command independent of page ($shape)"
    }
    assert (($sched.variants | length) == 20) "twenty declared variants"
    for shape in $spec.shapes {
        for g in (iota 31) {
            let view = ($clock.rows | where {|r| $r.shape == $shape and ($r.generation | into int) == $g })
            assert (($view | length) == 4) "four page sizes per generation"
            assert (($view | get count | uniq | length) == 1) "same edit same needle count"
        }
    }
    let variants = ($sched.variants | enumerate | each {|e|
        let v = $e.item
        let m = ($model.rows | get $e.index)
        assert ($m.page == $v.price.page and $m.shape == $v.shape) "variant grid"
        assert ($v.price == $m.price) "variant repeats the model price"
        assert ($v.held_extra == (192 + 3 * (96 + 12 * ((edits $v.shape) | length)))) "held extra"
        let rows = ($clock.rows | where {|r| $r.page == $m.page and $r.shape == $m.shape } | sort-by generation)
        assert (($rows | length) == 32) "one rotating trial"
        assert (($rows | get generation) == (iota 31)) "generations zero to thirty one"
        let debits = ($rows | where {|r| not $r.warmup } | get debit_ns)
        assert (($debits | length) == 31) "thirty one observations"
        assert (($v.ns | get 0) == $v.price.zero_ns) "model price first"
        assert (($v.ns | skip 1) == $debits) "observed prices"
        {index:$e.index page:$m.page shape:$v.shape zero_ns:$v.price.zero_ns held_extra:$v.held_extra obs:$debits}
    })
    let clock_checks = ($clock.rows | each {|r|
        let m = ($model.rows | where {|x| $x.page == $r.page and $x.shape == $r.shape } | get 0)
        let g = ($r.generation | into int)
        assert ($g >= 0 and $g <= 31) "generation bound"
        assert ($r.warmup == ($g == 0)) "warmup only at generation zero"
        assert (($r.build_ns | length) == 3) "build work recorded"
        for n in $r.build_ns {
            assert (($n == 0) == ($r.shape == "Fresh")) "build work only for a protected base"
            assert ($n <= 10_000_000_000) "bounded build"
        }
        assert (($r.sites_ns | length) == 3 and $r.compare_ns >= 0) "three validations"
        assert (($r.sites_ns | math min) > 0 and ($r.sites_ns | math max) <= 10_000_000_000) "bounded site durations"
        assert ($r.compare_ns <= 10_000_000_000) "bounded comparison"
        assert ($r.elapsed_ns == (($r.sites_ns | math max) + $r.compare_ns)) "elapsed is the slowest site"
        assert ($r.debit_ns == ($r.elapsed_ns + $m.price.command_bytes + 160)) "clock plus 160 binding plus 1 B/ns wire"
        assert ($r.debit_ns <= 10_000_000_000) "bounded observation"
        assert (($r.roots | length) == 3) "three site roots"
        assert (($r.roots | uniq | length) == 1) "one protected base"
        assert ((hex64 $r.request) and (hex64 $r.receipt)) "request and receipt"
        assert (($r.roots | all {|x| hex64 $x })) "site root digests"
        1
    } | math sum)
    assert (($sched.rows | get case) == (iota 111)) "calendar order"
    let cases = ($sched.rows | each {|r|
        let cal = (load ($data | path join $"calendars/($r.case).json") | get 0)
        assert ($r.transfer == ($r.case >= 48)) "partition order"
        assert ($r.id == (4 * ($r.case - 48 * (if $r.transfer {1} else {0})) + 2)) "state id"
        assert ($cal.probe_ns == $spec.probe_ns and $cal.width == 8) "envelope"
        assert ($cal.reserve_percent == 20 and $cal.frame_ns > 0) "reserve and frame"
        assert (($cal.lanes | get 1 | length) == $r.bulk) "bulk lane count"
        assert (($cal.lanes | get 1 | where hot | length) == 0) "no hot bulk job"
        assert (($cal.lanes | get 1 | where after_other != 0 | length) == 0) "no joint bulk job"
        assert (($cal.lanes | get 0 | where after_other > 1 | length) == 0) "hot dependency shape"
        assert (($r.variants | length) == 20) "twenty variants"
        for v in ($r.variants | enumerate) {
            let caps = $v.item.limit
            let proof = $v.item.proof
            assert (($caps | length) == 3 and ($proof | length) == 3) "three contract arms"
            assert (($caps | get 0) >= ($caps | get 1)) "nested contracts"
            assert (($caps | get 1) >= ($caps | get 2)) "nested contracts"
            for c in $caps {
                assert ($c >= 0) "limit not negative"
                assert ($c <= $cal.frame_ns) "limit inside the frame"
            }
            for p in (iota 2) {
                assert (((($caps | get $p) == 0) and (($proof | get $p) == null)) or ((($caps | get $p) > 0) and (($proof | get $p) != null))) "limit and witness agree"
                if ($proof | get $p) != null { assert (hex64 ($proof | get $p)) "witness digest" }
            }
            assert (($v.item.fill | length) == 4) "four flights"
            for f in $v.item.fill { assert ($f >= 0 and $f <= 4294967295) "bit mask width" }
            assert ((($prices | get $v.index).workspace_bytes) <= $cal.hold_bytes) "variant workspace fits the hold"
        }
        {case:$r.case part:(if $r.transfer {"transfer"} else {"primary"})}
    })
    let cells = ($sched.rows | each {|r|
        let part = if $r.transfer {"transfer"} else {"primary"}
        $r.variants | enumerate | each {|v|
            let vv = ($variants | get $v.index)
            let caps = $v.item.limit
            $spec.flights_ns | enumerate | each {|f|
                let flight = $f.item
                let mask = ($v.item.fill | get $f.index)
                let costs = ($vv.obs | each {|d| $d + $flight })
                let model = ($vv.zero_ns + $flight)
                mut allowed = if $model <= ($caps | get 0) { 1 } else { 0 }
                mut bit = 2
                for c in $costs {
                    if $c <= ($caps | get 0) { $allowed = $allowed + $bit }
                    $bit = $bit * 2
                }
                assert (($mask | bits and $allowed) == $mask) "Fill mask is a subset of the offline Pipeline set"
                let pipe = (count-le $costs ($caps | get 0))
                let filln = (popcount ($mask | bits shr 1))
                assert ($filln <= $pipe) "Fill observations stay inside the offline count"
                {
                    part:$part case:$r.case page:$vv.page shape:$vv.shape flight:$flight
                    deadline_model:($model <= $LIMIT) deadline_obs:(count-le $costs $LIMIT)
                    pipe_model:($model <= ($caps | get 0)) pipe_obs:$pipe
                    mixed_model:($model <= ($caps | get 1)) mixed_obs:(count-le $costs ($caps | get 1))
                    turn_model:($model <= ($caps | get 2)) turn_obs:(count-le $costs ($caps | get 2))
                    fill_model:(($mask | bits and 1) == 1) fill_obs:$filln fill_exact:($mask == $allowed)
                }
            }
        } | flatten
    } | flatten)
    let partitions = (["primary" "transfer"] | each {|part|
        let c = ($cells | where part == $part)
        let cases_n = ($cases | where part == $part | length)
        let model_total = $cases_n * 20 * 4
        let obs_total = $model_total * 31
        let flights = ($spec.flights_ns | each {|flight|
            let fc = ($c | where flight == $flight)
            {
                flight:$flight
                deadline:(arm-counts $fc "deadline" ($cases_n * 20) ($cases_n * 20 * 31))
                Pipeline:(arm-counts $fc "pipe" ($cases_n * 20) ($cases_n * 20 * 31))
                Mixed:(arm-counts $fc "mixed" ($cases_n * 20) ($cases_n * 20 * 31))
                Turn:(arm-counts $fc "turn" ($cases_n * 20) ($cases_n * 20 * 31))
                Fill:(arm-counts $fc "fill" ($cases_n * 20) ($cases_n * 20 * 31))
            }
        })
        {
            partition:$part cases:$cases_n
            deadline:(arm-counts $c "deadline" $model_total $obs_total)
            arms:{
                Pipeline:(arm-counts $c "pipe" $model_total $obs_total)
                Mixed:(arm-counts $c "mixed" $model_total $obs_total)
                Turn:(arm-counts $c "turn" $model_total $obs_total)
                Fill:(arm-counts $c "fill" $model_total $obs_total)
            }
            by_flight:$flights
        }
    })
    let table = ($variants | each {|v|
        let obs = ($v.obs | sort)
        {
            page:$v.page shape:$v.shape zero_ns:$v.zero_ns held_extra:$v.held_extra
            min:$obs.0 median:$obs.15 p90:$obs.27 max:$obs.30
            fits:($spec.flights_ns | each {|flight|
                {
                    flight:$flight model:(($v.zero_ns + $flight) <= $LIMIT)
                    obs:(count-le ($v.obs | each {|d| $d + $flight }) $LIMIT)
                }
            })
        }
    })
    {
        schema:"qoredb-splice/audit/hot/v1" qualification_evidence:false
        plan_sha256:$plan protocol_sha256:$protocol chronology_sha256:$clock_sha
        model_sha256:(digest ($data | path join "model.out"))
        schedule_sha256:(digest ($data | path join "schedule.out"))
        verified_sha256:(digest ($data | path join "verified.out"))
        limit_ns:$LIMIT flights_ns:$spec.flights_ns
        variants:$table partitions:$partitions selectors:(selectors $sched)
        checks:{
            model_rows:20 price_fields:300 clock_rows:$clock_checks calendar_cases:($cases | length)
            variant_prices:20 observed_prices:620 held_extra:20 state_ids:112 bulk_lanes:112
            limits:6720 fill_cells:8960 fill_subset_offline:8960 fill_exact_offline:($cells | where fill_exact | length)
        }
    }
}

def arm-check [arm:record expected:list] {
    let tree = ($arm.tree)
    assert ($tree == $expected) "canonical bands"
    let covered = ($tree | where fits | each {|b| $b.len} | append 0 | math sum)
    assert ($arm.covered == $covered) "witness columns"
    mut edge = 0
    for b in $tree {
        assert ($b.at == $edge) "ordered partition"
        assert ($b.len > 0) "positive band"
        $edge = $edge + $b.len
    }
    assert ($edge == 12500) "covers the record"
    let spots = ([($tree | each {|b| [$b.at ($b.at + $b.len - 1)] } | flatten) 17 64 6249 12482] | flatten | uniq | sort)
    assert (($arm.checks | get position) == $spots) "every leaf edge and named column"
    for c in $arm.checks {
        let b = ($tree | where {|x| $x.at <= $c.position and $c.position < $x.at + $x.len } | get 0)
        assert ($c.opened == 8 * $b.len) "opened bytes"
        assert ($c.proof == $b.proof_bytes) "carried proof bytes"
        assert ($c.changed_bytes_rejected) "changed old bytes rejected"
        assert ($c.before.len == $BASE and $c.after.len == $BASE) "preserved body length"
        assert ($c.before.hash != $c.after.hash) "changed field changes the root"
        assert ((($c.after.hash | length) == 32) and (($c.before.hash | length) == 32)) "root digests"
    }
    assert ((($arm.checks | each {|c| $c.before.hash | to json } | uniq | length) == 1)) "one protected base"
    {covered:$covered bands:($tree | length) checks:($arm.checks | length) column:$spots}
}

def fields-row [row:record flight:int] {
    let p = $row.plan
    assert ($p.schema == "qoredb-goals/field-space/v1") "field plan schema"
    assert ($p.task == {task:"qoredb.multi-pb", failure_family:"protected-edit-reuse"}) "field task"
    assert ($p.records == 8 and $p.row_bytes == 12500 and $p.max_depth == 16) "field scope"
    assert ($p.limit_ns == $LIMIT and $p.flight_ns == $flight) "field budget and flight"
    let search = (field-search 8 12500 16 $flight)
    let b = $row.bound
    assert ($b.max_leaf == $search.max_leaf) "largest leaf per depth"
    assert ($b.full_capacity == $search.full_capacity) "full capacity recurrence"
    assert ($b.with_gap == $search.with_gap) "gap recurrence"
    assert ($b.all == $search.all) "universal flag"
    assert ($b.tree == $search.tree) "canonical fixed tree"
    assert ($b.covered == $search.covered) "covered columns"
    assert ($b.prior_index_bytes == $search.prior_index_bytes) "earlier protected index"
    assert ($b.min_trees == $search.min_trees) "fixed trees needed"
    let expected = $search.tree
    let covered = $search.covered
    assert ($row.selected.covered == $covered) "attained optimum"
    assert ($row.selected.tree == $expected) "selected tree is the bound witness"
    let selected = (arm-check $row.selected $expected)
    let header = (arm-check $row.header (band-tree [{at:0 len:64 depth:1} {at:64 len:12436 depth:1}] $flight))
    let whole = (arm-check $row.whole (band-tree [{at:0 len:12500 depth:0}] $flight))
    assert ((($row.whole.checks | get corrupt_sibling_rejected | uniq | length) == 1)) "whole record has no sibling"
    assert (($row.selected.checks | get corrupt_sibling_rejected | all {|x| $x })) "corrupt sibling rejected"
    {
        flight:$flight limit_ns:$LIMIT record_bytes:12500
        max_leaf:$search.max_leaf full_capacity:$search.full_capacity with_gap:$search.with_gap
        covered:$covered all:$b.all min_trees:$b.min_trees
        bands:($expected | length) band_ns:($expected | get ns) band_proof:($expected | get proof_bytes)
        prior_index_bytes:$b.prior_index_bytes
        selected:$selected header:$header whole:$whole
    }
}

export def fields [data:path] {
    let plan = (digest $PLAN)
    let note = (open --raw $FIELDS)
    let ext = ($note | hash sha256)
    let f = (stage $data "fields.out")
    assert ($f.schema == "qoredb-splice/fields/v1" and $f.qualification_evidence == false) "fields schema"
    assert ($f.plan_sha256 == $plan and $f.extension_sha256 == $ext) "fields binding"
    assert (($f.rows | length) == 4) "four flights"
    for name in ["model.out" "chronology.json" "schedule.out"] {
        assert (($note | str contains (digest ($data | path join $name)))) $"note binds ($name)"
    }
    let rows = ($f.rows | enumerate | each {|e|
        assert ($e.item.plan.flight_ns == ($FLIGHTS | get $e.index)) "flight order"
        fields-row $e.item $e.item.plan.flight_ns
    })
    let uniform = (scatter-sweep)
    assert ($uniform.widths == $f.uniform.widths) "uniform enumeration"
    assert ($uniform.arms == $f.uniform.arms) "uniform arms"
    assert ($uniform.fits == $f.uniform.fits) "uniform fits"
    assert ($uniform.minimum_ns_page == $f.uniform.minimum_ns_page) "uniform minima"
    assert ($uniform.prices_sha256 == $f.uniform.prices_sha256) "uniform price table"
    assert ($uniform.min_zero_ns > $LIMIT) "no uniform width fits"
    assert ($uniform.min_reseal_ns > $LIMIT) "no reseal width fits"
    {
        schema:"qoredb-splice/audit/fields/v1" qualification_evidence:false
        plan_sha256:$plan extension_sha256:$ext limit_ns:$LIMIT
        rows:($rows | each {|r|
            {
                flight:$r.flight covered:$r.covered all:$r.all min_trees:$r.min_trees
                bands:$r.bands band_ns:$r.band_ns band_proof:$r.band_proof
                max_leaf:$r.max_leaf full_capacity:$r.full_capacity with_gap:$r.with_gap
                prior_index_bytes:$r.prior_index_bytes
                arms:{selected:$r.selected.covered header:$r.header.covered whole:$r.whole.covered
                    checks:($r.selected.checks + $r.header.checks + $r.whole.checks)}
            }
        })
        exercise_checks:(($rows | each {|r| $r.selected.checks + $r.header.checks + $r.whole.checks }) | math sum)
        uniform:{widths:$uniform.widths arms:$uniform.arms fits:$uniform.fits
            minimum_ns_page:$uniform.minimum_ns_page prices_sha256:$uniform.prices_sha256
            branch_checks:$uniform.branch_checks}
    }
}
