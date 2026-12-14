# Replay depth witnesses; the full cell sweep is in weave-depth.

use weave-depth-space.nu *
use weave-depth-page.nu [entry_sizes, ceil_page, pack, widest, rows, seek_rows, axes]

const ROOT = (path self | path dirname | path dirname)
const SHAPES = ["Forward", "Weave", "Corrections", "Ties"]
const RUNS = [1, 2, 4, 8, 16, 32, 64, 128]
const LAYOUTS = ["Ticks", "Marks", "Order", "Pruned"]

use weave-depth-state.nu [chk, bump, ilog2, shape_state]


export def depths [data: path] {
  let doc = (open --raw $data | from json)
  mut fails = []
  mut tally = { reading: 0, grid: 0, path: 0, marks: 0, geometry: 0, probes: 0, audit: 0 }
  mut limits = []
  mut totals = {
    rows: ($doc.rows? | default [] | length)
    proofs: 0
    positions: 0
    marks: 0
    restored: 0
    earlier_run: 0
    pages: 0
    key_bytes: 0
    prefix_pages: 0
    work: 0
    cold: 0
  }
  let tiny = (selftest)
  $fails = (chk ($tiny.smaller_correct == 0) "minimum retained subset (tiny exhaustive)" $fails)
  $tally = (bump $tally audit $tiny.masks)

  let plan_raw = (open --raw ($ROOT | path join "docs/research/weave-plan.json"))
  let proto_raw = (open --raw ($ROOT | path join "docs/research/weave-protocol.md"))
  let cost_raw = (open --raw ($ROOT | path join "docs/research/weave-cost.md"))
  let plan = ($plan_raw | from json)
  let dir = ($data | path dirname)
  let sel = ($dir | path join "select.json")
  let price = ($dir | path join "compact-price.out")
  $fails = (chk (($plan_raw | hash sha256) == $doc.plan_sha256) "plan digest" $fails)
  $fails = (chk (($proto_raw | hash sha256) == $doc.protocol_sha256) "protocol digest" $fails)
  $fails = (chk (($cost_raw | hash sha256) == $doc.cost_sha256) "cost digest" $fails)
  $fails = (chk (($sel | path exists) and (($sel | path expand | open --raw | hash sha256) == $plan.select_sha256)) "select digest" $fails)
  $fails = (chk (($price | path exists) and (($price | path expand | open --raw | hash sha256) == $plan.price_sha256)) "price digest" $fails)
  $fails = (chk ($doc.schema == "qoredb-weave/depth/v1") "depth schema" $fails)
  $fails = (chk ($doc.qualification_evidence == false) "no qualification claim" $fails)
  $fails = (chk ($plan.runs == $RUNS) "plan runs" $fails)
  $fails = (chk ($plan.shapes == $SHAPES) "plan shapes" $fails)
  $fails = (chk ($plan.layouts == $LAYOUTS) "plan layouts" $fails)
  $fails = (chk ($plan.band == $BAND) "plan band" $fails)
  $fails = (chk ($plan.keys == $KEYS) "plan keys" $fails)
  $fails = (chk ($plan.branches == 4) "plan branches" $fails)
  $fails = (chk ($plan.positions == 8) "plan positions" $fails)
  $fails = (chk ($plan.publication_ns == 32000) "plan publication" $fails)
  $fails = (chk ($plan.record == 5120) "plan record" $fails)
  $fails = (chk ($plan.query == 4096) "plan query" $fails)
  $fails = (chk ((($plan | columns) | any {|c| $c == "task" })) "plan task key" $fails)
  $tally = (bump $tally reading 18)

  let rows = ($doc.rows? | default [])
  let proofs = ($doc.proofs? | default [])
  $fails = (chk (($rows | length) == 128) "row count" $fails)
  $fails = (chk (($proofs | length) == 32) "proof count" $fails)
  $fails = (chk ((($rows | each {|r| $"($r.shape)/($r.runs)/($r.layout)" } | uniq | length)) == 128) "row grid unique" $fails)
  $fails = (chk ((($proofs | each {|r| $"($r.shape)/($r.runs)" } | uniq | length)) == 32) "proof grid unique" $fails)
  for shape in $SHAPES {
    for r in $RUNS {
      $fails = (chk (not (($proofs | where shape == $shape and runs == $r | is-empty))) $"proof ($shape)/($r)" $fails)
      for layout in $LAYOUTS {
        $fails = (chk (not (($rows | where shape == $shape and runs == $r and layout == $layout | is-empty))) $"row ($shape)/($r)/($layout)" $fails)
      }
    }
  }
  $tally = (bump $tally grid (128 + 32 + 128))

  for shape in $SHAPES {
    let st = (shape_state $shape $RUNS)
    $fails = (chk ($st.violations == 0) $"band audit ($shape)" $fails)
    $tally = (bump $tally audit $st.audited)
    let vecs = $st.vecs
    let dmap = $st.dmap
    # path geometry: lengths, sibling common prefix, depth prefixes
    for i in 0..63 {
      let br = ($i mod 4)
      let times = ($vecs | get $i)
      $fails = (chk (($times | length) == (path_len $br 128)) $"path length ($shape)/$i" $fails)
      $fails = (chk (($times | take 9) == (($vecs | get ($i - $br)) | take 9)) $"sibling prefix ($shape)/$i" $fails)
      for r in $RUNS {
        $fails = (chk (($times | take (path_len $br $r)) == (clocks $shape ($i // 4) $br $r)) $"depth prefix ($shape)/$i/($r)" $fails)
      }
    }
    $tally = (bump $tally path (64 * 10))

    # prefix property of the retained subset for the smallest extensions
    for r in [1 4] {
      for i in 0..63 {
        let br = ($i mod 4)
        let len = (path_len $br $r)
        let full = (($st.dmarks | get ($dmap | get $i)) | where introduced_at <= $len)
        let again = ((marks (($vecs | get $i) | take $len)).marks)
        $fails = (chk (($full | to json -r) == ($again | to json -r)) $"mark prefix ($shape)/$i/($r)" $fails)
      }
      $tally = (bump $tally marks 64)
    }

    # geometry: retained counts for every integer run count, because the frozen
    # cost model prices old_bytes and prefix_pages at run counts 1..R
    mut kcall = []
    for i in 0..63 {
      let d = ($dmap | get $i)
      let row = ($st.intr | get $d)
      mut row2 = []
      for r in 1..128 {
        $row2 = ($row2 | append (lb $row ((path_len ($i mod 4) $r) + 1)))
      }
      $kcall = ($kcall | insert $i $row2)
    }
    let kca = $kcall
    for layout in $LAYOUTS {
      mut pages_r = []
      mut pack_r = []
      for r in 1..128 {
        let lens = (0..63 | each {|i| path_len ($i mod 4) $r })
        let kc = (0..63 | each {|i| ($kca | get $i) | get ($r - 1) })
        let pk = (pack (entry_sizes $layout $lens $kc))
        $pages_r = ($pages_r | append $pk.pages)
        $pack_r = ($pack_r | append $pk)
      }
      for j in 0..7 {
        let r = ($RUNS | get $j)
        let lens = (0..63 | each {|i| path_len ($i mod 4) $r })
        let kc = (0..63 | each {|i| ($kca | get $i) | get ($r - 1) })
        let sizes = (entry_sizes $layout $lens $kc)
        let pk = ($pack_r | get ($r - 1))
        let old = (if $r == 1 { { pages: 0, bytes: 0 } } else { $pack_r | get ($r - 2) })
        let old = (if $r == 1 { { pages: 0, bytes: 0 } } else { { pages: ($old.pages), bytes: ($old.key_bytes) } })
        let found = ($rows | where shape == $shape and runs == $r and layout == $layout)
        if ($found | is-empty) {
          $fails = ($fails | append $"missing row ($shape)/($r)/($layout)")
          continue
        }
        let row = ($found | first)
        $fails = (chk (($row.sizes) == $sizes) $"sizes ($shape)/($r)/($layout)" $fails)
        $fails = (chk ($row.pages == $pk.pages) $"pages ($shape)/($r)/($layout)" $fails)
        $fails = (chk ($row.key_bytes == $pk.key_bytes) $"key bytes ($shape)/($r)/($layout)" $fails)
        $fails = (chk ($row.old_pages == $old.pages) $"old pages ($shape)/($r)/($layout)" $fails)
        $fails = (chk ($row.old_bytes == $old.bytes) $"old bytes ($shape)/($r)/($layout)" $fails)
        $fails = (chk ($row.prefix_pages == ($pages_r | take $r | math sum)) $"prefix pages ($shape)/($r)/($layout)" $fails)
        let positions = ($lens | math sum)
        let maxpath = ($lens | math max)
        $fails = (chk ($row.positions == $positions) $"positions ($shape)/($r)/($layout)" $fails)
        $fails = (chk ($row.builder.clock_bytes == (4 * $positions)) $"clock bytes ($shape)/($r)/($layout)" $fails)
        $fails = (chk ($row.builder.max_path == $maxpath) $"max path ($shape)/($r)/($layout)" $fails)
        $fails = (chk ($row.builder.output == ($pk.pages * $PAGE + 1024)) $"output ($shape)/($r)/($layout)" $fails)
        $fails = (chk ($row.builder.largest_sort == (if $layout == "Ticks" or $layout == "Marks" { 0 } else { $sizes | math max })) $"largest sort ($shape)/($r)/($layout)" $fails)
        if $layout == "Ticks" or $layout == "Marks" {
          let w = (widest $sizes)
          $fails = (chk ($row.work == $w.value) $"work ($shape)/($r)/($layout)" $fails)
          $fails = (chk ($row.cold == (ceil_page $w.value)) $"cold ($shape)/($r)/($layout)" $fails)
          $fails = (chk ($row.witness.path == $w.index) $"witness ($shape)/($r)/($layout)" $fails)
          $tally = (bump $tally probes 1)
        } else {
          let wp = ($row.witness.bytes | get 0)
          let wc = ($row.witness.bytes | get 1)
          let wt = ($row.witness.bytes | get 2)
          let pp = ($row.witness.pages | get 0)
          let pc = ($row.witness.pages | get 1)
          let pt = ($row.witness.pages | get 2)
          let br = ($wp mod 4)
          let tl = (path_len $br $r)
          let times = (($vecs | get $wp) | take $tl)
          let ms = (($st.dmarks | get ($dmap | get $wp)) | where introduced_at <= $tl | each {|m| $m.position })
          let rws = (rows $layout $times $ms)
          let cols = (axes $rws)
          # the cold witness can name a different path than the byte witness
          let ptl = (path_len ($pp mod 4) $r)
          let ptimes = (($vecs | get $pp) | take $ptl)
          let pms = (($st.dmarks | get ($dmap | get $pp)) | where introduced_at <= $ptl | each {|m| $m.position })
          let pcols = (axes (rows $layout $ptimes $pms))
          $fails = (chk ($wc >= 0 and $wc <= $tl and $wt >= -1) $"witness range ($shape)/($r)/($layout)" $fails)
          let a = (seek_rows $cols.ts $cols.ps $wc $wt)
          let b = (seek_rows $pcols.ts $pcols.ps $pc $pt)
          $fails = (chk ($a.bytes == $row.work) $"probe bytes ($shape)/($r)/($layout)" $fails)
          $fails = (chk ($b.pages == $row.cold) $"probe cold ($shape)/($r)/($layout)" $fails)
          let m = ($rws | length)
          let h = ((ilog2 ($m)) + 1)
          $fails = (chk ($row.work <= 8 * 4 * $h) $"work bound ($shape)/($r)/($layout)" $fails)
          $fails = (chk ($row.work <= 8 * $m) $"work ceiling ($shape)/($r)/($layout)" $fails)
          $fails = (chk ($row.cold <= (ceil_page $row.key_bytes)) $"cold bound ($shape)/($r)/($layout)" $fails)
          $fails = (chk ($row.work mod 8 == 0) $"work granularity ($shape)/($r)/($layout)" $fails)
          $tally = (bump $tally probes 5)
          # sampled independent scan: the reported peak must not be beaten
          let cs = (cells $times)
          let cuts = ([0 ($tl // 2) $tl] | uniq)
          let cmid = (($cs | length) // 2)
          let bs = ([($cs | first) ($cs | get $cmid) ($cs | last)] | uniq)
          mut peak = 0
          mut pk = 0
          for c in $cuts {
            for bnd in $bs {
              let pr = (seek_rows $cols.ts $cols.ps $c $bnd)
              if $pr.bytes > $peak { $peak = $pr.bytes }
              if $pr.pages > $pk { $pk = $pr.pages }
            }
          }
          $fails = (chk ($row.work >= $peak) $"sampled work ($shape)/($r)/($layout)" $fails)
          $fails = (chk ($row.cold >= $pk) $"sampled cold ($shape)/($r)/($layout)" $fails)
          $tally = (bump $tally probes (($cuts | length) * ($bs | length) + 2))
          # exhaustive cell enumeration where the distinct-history set is tiny
          if $r == 1 and ($shape == "Forward" or $shape == "Weave") {
            mut exact_bytes = 0
            mut exact_pages = 0
            mut seen_t = []
            for e in 0..63 {
              let tl2 = (path_len ($e mod 4) 1)
              let tvec = (($vecs | get $e) | take $tl2 | to json -r)
              if not ($tvec in $seen_t) {
                $seen_t = ($seen_t | append $tvec)
                let t2 = (($vecs | get $e) | take $tl2)
                let m2 = (($st.dmarks | get ($dmap | get $e)) | where introduced_at <= $tl2 | each {|m| $m.position })
                let cc = (axes (rows $layout $t2 $m2))
                let css = (cells $t2)
                for c in 0..$tl2 {
                  for bnd in $css {
                    let q = (seek_rows $cc.ts $cc.ps $c $bnd)
                    if $q.bytes > $exact_bytes { $exact_bytes = $q.bytes }
                    if $q.pages > $exact_pages { $exact_pages = $q.pages }
                  }
                }
              }
            }
            $fails = (chk ($row.work == $exact_bytes) $"exact work ($shape)/($layout)" $fails)
            $fails = (chk ($row.cold == $exact_pages) $"exact cold ($shape)/($layout)" $fails)
            $tally = (bump $tally probes 2)
          }
        }
        $tally = (bump $tally geometry 12)
        $totals = ($totals
          | update pages ($totals.pages + $row.pages)
          | update key_bytes ($totals.key_bytes + $row.key_bytes)
          | update prefix_pages ($totals.prefix_pages + $row.prefix_pages)
          | update work ($totals.work + $row.work)
          | update cold ($totals.cold + $row.cold))
      }
    }

    # proofs per depth
    for j in 0..7 {
      let r = ($RUNS | get $j)
      let lens = (0..63 | each {|i| path_len ($i mod 4) $r })
      let kc = (0..63 | each {|i| ($kca | get $i) | get ($r - 1) })
      let found = ($proofs | where shape == $shape and runs == $r)
      if ($found | is-empty) {
        $fails = ($fails | append $"missing proof ($shape)/($r)")
        continue
      }
      let proof = ($found | first)
      let positions = ($lens | math sum)
      mut marks_total = 0
      mut restored_total = 0
      mut earlier_total = 0
      mut peak = 0
      mut points = 0
      mut restored_paths = []
      for i in 0..63 {
        let d = ($dmap | get $i)
        let k = ($kc | get $i)
        $marks_total = $marks_total + $k
        $restored_total = $restored_total + (($st.rest | get $d) | get $k)
        $earlier_total = $earlier_total + (($st.back | get $d) | get $k)
        $restored_paths = ($restored_paths | append (($st.rest | get $d) | get $k))
        let pk = (($st.peak | get $d) | get $k)
        if $pk > $peak { $peak = $pk }
        let dc = (($st.dcount | get $d) | get $j)
        $points = $points + (($dc + 1) * (($lens | get $i) + 1))
      }
      $fails = (chk ($proof.positions == $positions) $"proof positions ($shape)/($r)" $fails)
      $fails = (chk ($proof.marks == $marks_total) $"proof marks ($shape)/($r)" $fails)
      $fails = (chk ($proof.restored == $restored_total) $"proof restored ($shape)/($r)" $fails)
      $fails = (chk ($proof.earlier_run == $earlier_total) $"proof earlier run ($shape)/($r)" $fails)
      $fails = (chk ($proof.max_added == $peak) $"proof max added ($shape)/($r)" $fails)
      $fails = (chk ($proof.points == $points) $"proof points ($shape)/($r)" $fails)
      $fails = (chk (($proof.path_counts) == $kc) $"proof path counts ($shape)/($r)" $fails)
      $fails = (chk (($proof.path_restored) == $restored_paths) $"proof path restored ($shape)/($r)" $fails)
      $fails = (chk ($proof.without_restoration_wrong >= 0) $"naive count sign ($shape)/($r)" $fails)
      $fails = (chk (($proof.details | length) == (if $r == 2 { 64 } else { 0 })) $"proof details length ($shape)/($r)" $fails)
      $tally = (bump $tally marks 10)
      $totals = ($totals | update proofs ($totals.proofs + 1))
      $totals = ($totals
        | update positions ($totals.positions + $positions)
        | update marks ($totals.marks + $marks_total)
        | update restored ($totals.restored + $restored_total)
        | update earlier_run ($totals.earlier_run + $earlier_total))

      if $r == 2 {
        # exhaustive two-run audit over every cut and every distinct-clock cell
        mut naive_sum = 0
        mut audited = []
        mut got_by = []

        for i in 0..63 {
          let d = ($dmap | get $i)
          if not ($d in $audited) {
            $audited = ($audited | append $d)
            let len = (path_len ($i mod 4) 2)
            let times = (($vecs | get $i) | take $len)
            let ms = (($st.dmarks | get $d) | where introduced_at <= $len)
            let ak = (audit_kept $times $ms)
            let an = (audit_naive $times $ms)
            $fails = (chk ($ak.wrong == 0) $"two-run retained audit ($shape)" $fails)
            let mult = ($dmap | where {|x| $x == $d } | length)
            $naive_sum = $naive_sum + ($an.wrong * $mult)
            let got = (if $an.first.kind == "none" { null } else { [$an.first.cut, $an.first.time, $an.first.full, $an.first.naive] })
            $got_by = ($got_by | insert $d ($got | to json -r))
            let nc = (necessary $times $ms)
            $fails = (chk (($nc.redundant | length) == 0) $"two-run minimality ($shape)" $fails)
            $tally = (bump $tally audit 3)
          }
        }
        $fails = (chk ($naive_sum == $proof.without_restoration_wrong) $"two-run naive count ($shape)" $fails)
        for det in $proof.details {
          let want = ($det.lost | to json -r)
          let got = ($got_by | get ($dmap | get $det.path))
          $fails = (chk ($got == $want) $"two-run lost witness ($shape)/($det.path)" $fails)
          let len = (path_len ($det.path mod 4) 2)
          let mine = (($st.dmarks
            | get ($dmap | get $det.path))
            | where introduced_at <= $len
            | each {|m| { introduced_at: $m.introduced_at, position: $m.position, time: $m.time } })
          $fails = (chk (($mine | to json -r) == ($det.marks | to json -r)) $"two-run marks ($shape)/($det.path)" $fails)
        }
        $tally = (bump $tally audit (1 + 2 * ($proof.details | length)))
      } else if $r > 2 {
        $limits = ($limits | append "without_restoration_wrong for runs>2")
      }
      # sound implication: with no restored mark the naive variant retains the
      # same map, so its wrong count must be zero
      if $r > 2 and $restored_total == 0 {
        $fails = (chk ($proof.without_restoration_wrong == 0) $"naive count zero ($shape)/($r)" $fails)
      }
    }
  }

  let ok = (($fails | length) == 0)
  {
    ok: $ok
    data: ($data | path basename)
    schema: $doc.schema
    plan_sha256: $doc.plan_sha256
    rows: ($rows | length)
    proofs: ($proofs | length)
    checks: $tally
    totals: $totals
    failures: ($fails | first 8)
    failures_total: ($fails | length)
    not_recomputed: ($limits | uniq)
  }
}

