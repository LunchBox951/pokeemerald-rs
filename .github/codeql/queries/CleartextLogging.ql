/**
 * @name Cleartext logging of sensitive information
 * @description Logging sensitive information in plaintext can
 *              expose it to an attacker. Sinks in test code are not
 *              reported.
 * @kind path-problem
 * @problem.severity warning
 * @security-severity 7.5
 * @precision high
 * @id pokeemerald-rs/cleartext-logging
 * @tags security
 *       external/cwe/cwe-312
 *       external/cwe/cwe-359
 *       external/cwe/cwe-532
 */

// This replaces the stock `rust/cleartext-logging`, which
// `codeql-config.yml` excludes. Sources, barriers and flow are the stock
// query's; only the sink differs. A test assertion's message is not a log: it
// reaches a failing test's output and nothing else, and its values are
// fixtures, so a game term such as `gender` or `secret_base` matching the
// sensitive-name heuristic there is never a finding.
import rust
import codeql.rust.dataflow.DataFlow
import codeql.rust.dataflow.TaintTracking
import codeql.rust.internal.PathResolution as PathResolution
import codeql.rust.security.CleartextLoggingExtensions

/** Holds if `fn` is a `#[test]` function. */
predicate isTestFunction(Function fn) {
  fn.getAnAttr().(Attr).getMeta().(PathMeta).getPath().getText() = "test"
}

/**
 * Holds if `m` is a test module: named `tests`, `test`, `*_tests` or `*_test`,
 * and either behind a `cfg` attribute or inside other test code. The library
 * does not expose the atom in `cfg(test)`, so the repository's naming
 * convention for test modules stands in for it. Other `cfg(test)` items, such
 * as a `test_support` module or a test-only helper in a production module, are
 * still checked.
 */
predicate isTestModule(Module m) {
  m.getName().getText().regexpMatch("(.*_)?tests?") and
  (
    m.getAnAttr().(Attr).getMeta() instanceof CfgMeta
    or
    isTestCode(m.getLocation())
  )
}

/** Holds if `inner` lies within `outer` in the same file. */
bindingset[outer, inner]
predicate within(Location outer, Location inner) {
  outer.getFile() = inner.getFile() and
  outer.getStartLine() <= inner.getStartLine() and
  outer.getEndLine() >= inner.getEndLine()
}

/** Holds if `file` holds only test code. */
predicate isTestFile(File file) {
  file.getRelativePath().regexpMatch("(.*/)?tests/.*")
  or
  exists(Module m, SourceFile source |
    PathResolution::fileImport(m, source) and
    file = source.getFile()
  |
    isTestModule(m) or isTestCode(m.getLocation())
  )
}

/** Holds if `loc` lies in test code. */
predicate isTestCode(Location loc) {
  isTestFile(loc.getFile())
  or
  exists(Function fn | isTestFunction(fn) and within(fn.getLocation(), loc))
  or
  exists(Module m | m.hasItemList() and isTestModule(m) and within(m.getLocation(), loc))
}

module CleartextLoggingConfig implements DataFlow::ConfigSig {
  import CleartextLogging

  predicate isSource(DataFlow::Node source) { source instanceof Source }

  predicate isSink(DataFlow::Node sink) {
    sink instanceof Sink and
    not isTestCode(sink.getLocation())
  }

  predicate isBarrier(DataFlow::Node barrier) { barrier instanceof Barrier }

  predicate isBarrierIn(DataFlow::Node node) {
    // Report only the closest source, as the stock query does.
    isSource(node)
  }

  predicate isAdditionalFlowStep(DataFlow::Node node1, DataFlow::Node node2) {
    // Flow from `a` to `&a`.
    node2.asExpr().(RefExpr).getExpr() = node1.asExpr()
  }

  predicate allowImplicitRead(DataFlow::Node node, DataFlow::ContentSet c) {
    // Flow out of tuple content at sinks.
    isSink(node) and
    c.getAReadContent() instanceof DataFlow::TuplePositionContent
  }

  predicate observeDiffInformedIncrementalMode() { any() }
}

module CleartextLoggingFlow = TaintTracking::Global<CleartextLoggingConfig>;

import CleartextLoggingFlow::PathGraph

from CleartextLoggingFlow::PathNode source, CleartextLoggingFlow::PathNode sink
where CleartextLoggingFlow::flowPath(source, sink)
select sink.getNode(), source, sink, "This operation writes $@ to a log file.", source,
  source.getNode().toString()
