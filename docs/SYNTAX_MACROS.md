# Vela Tier 1 Syntax, Enforestation, & Hygienic Macros

Vela achieves Lisp-like syntactic extensibility without S-expressions by separating **grouping** (`vela-shrubbery`) from **enforestation and macro expansion** (`vela-macro`), inspired by **Honu** and **Rhombus**.

---

## 1. The Braced Shrubbery Tree

The `vela-shrubbery` parser has **no knowledge** of keywords (`fn`, `let`, `match`), operator precedence, or types. It only validates balanced delimiters and splits tokens into **Groups**:

- **`( ... )` (`Delimiter::Paren`)**: Argument lists, tuples, grouping. Groups separated by `,`.
- **`[ ... ]` (`Delimiter::Bracket`)**: Variants, indexing, slices. Groups separated by `,`.
- **`{ ... }` (`Delimiter::Brace`)**: Blocks, records, macro bodies. Groups separated by `;` or newlines (and `,` inside record literals/patterns).

### Tree Representation
```text
Group  := [Shrub, Shrub, ...]
Shrub  := Atom(Token) | Delimited(Paren | Bracket | Brace, Vec<Group>)
```

For example, `if x > 0 { return x + 1 }` is simply a single `Group`:
```text
[ Atom(if), Atom(x), Atom(>), Atom(0), Delimited(Brace, [[ Atom(return), Atom(x), Atom(+), Atom(1) ]]) ]
```
Because the parser doesn't hardcode `if` or `>`, any Tier 1 macro can introduce new control flow, infix operators, or embedded DSLs inside `{ ... }`.

---

## 2. Enforestation (From Flat Groups to AST)

`vela-macro` walks each `Group` left-to-right using **Pratt-style enforestation**:

1. **Prefix / Head Position**:
   - Look at the leading `Shrub`.
   - If it is a bound **prefix macro** or built-in form (`fn`, `let`, `if`, `match`, `unless`), invoke its expander, passing the remainder of the `Group`.
   - If it is a literal or variable, parse it as an atomic expression.
   - If followed immediately by `Delimited(Paren, ...)` (e.g., `f(a, b)`), enforest as a function call.
   - If followed immediately by `Delimited(Bracket, ...)` (e.g., `arr[i]`), enforest as indexing.
2. **Infix / Tail Position**:
   - If the next `Shrub` is a bound **infix operator** or **infix macro** (e.g., `+`, `*`, `.`, `|>`, `=`), check its precedence and associativity against the current minimum binding power.
   - Recursively enforest the right-hand side.

---

## 3. Binding Spaces (Rhombus-Style Contexts)

To prevent syntactic collisions between expressions, patterns, and types, identifiers and operators are resolved within **Binding Spaces**:

| Binding Space | Used For | Examples |
| --- | --- | --- |
| **`expr`** | Runtime & `comptime` expressions | `{ x: 1, y: 2 }` (record literal), `a \| b` (bitwise/pipe) |
| **`pat`** | `let` and `match` patterns | `{ x, ..rest }` (row-split), `Ok(v)` (variant pattern) |
| **`type`** | Type & row annotations | `{ x: i32, ..R }` (record type), `[ Ok(i32) \| ..R ]` (variant type), `&mut T` |
| **Custom** | User-defined DSLs | e.g., `sql { ... }`, `fsm { ... }` |

Each macro explicitly declares which binding space it operates in (defaulting to `expr`), so `{ ... }` or `..` can have completely clean, unambiguous meanings in `expr`, `pat`, and `type`.

---

## 4. Hygiene (Sets of Scopes)

Vela uses **Sets of Scopes** hygiene (Flatt 2016):
- Every `Atom` token carries a `ScopeSet` (a set of `ScopeId`s).
- When a Tier 1 macro expands:
  1. A fresh `ScopeId` (`s_macro`) is created for that expansion step.
  2. `s_macro` is added to every token **introduced by the macro's template**.
  3. Tokens captured from the **call site** keep their original `ScopeSet`s without `s_macro`.
- When resolving a variable reference, the expander selects the binding whose `ScopeSet` is the largest subset of the reference's `ScopeSet`. This guarantees:
  - Macro-introduced locals never accidentally shadow or capture call-site variables.
  - Call-site expressions passed into a macro still resolve in the caller's lexical scope.

---

## 5. Tier 1 Macro Definition & Bridge to Tier 2

Tier 1 macros use the same `::` static binding syntax and match over Shrubbery patterns:

```text
// Declarative Tier 1 macro in `expr` space (the default)
unless :: macro ($cond: expr, $body: brace) {
    if !($cond) $body
}

// Explicit binding space: `macro expr`, `macro pat`, or `macro type`
make_pair :: macro pat ($x: ident) {
    (Some($x), None)
}

// Usage:
unless x == 0 {
    println("non-zero")
}
```

Macros are **ordinary static declarations in the namespace**, not textual
substitutions. A macro binds a name in its declared binding space (`expr`,
`pat`, or `type`, defaulting to `expr`), lives in the current lexical scope
alongside functions/types/traits, and is resolved during enforestation by the
same `(binding space, name, scope-set)` lookup as any other static binding.
Shadowing and block-local scoping therefore work identically, and a macro
bound in one binding space is never invoked from another one. Templates are
compiled from the Shrubbery tree and instantiated as syntax objects with a
fresh macro scope (hygiene), then re-enforested; invocations never splice raw
text.

### Disambiguation Rules (LL(1))
- `{ ... }` in `expr` space is **always** a block; anonymous structural record literals use `.{ x: 1, y: 2 }` and nominal structs use `Point.{ x: 1, y: 2 }`.
- `fn(...)` is **always** a function; `( ... )` is **always** a tuple or grouping expression.
- `::` and `:=` / `: T =` always declare bindings (comptime `::` bindings follow `<name> :: <kind> <constructor>` with `fn`, `data`, `alias`, `trait`, `macro`, or `comptime`, including nested declarations inside blocks); `=` alone is always reassignment.

### Pattern Matchers
- `$x: expr` — enforests one expression from the current `Group`.
- `$x: ident` — matches a single identifier `Atom`.
- `$x: brace` / `$x: paren` / `$x: bracket` — matches a delimited block.
- `$( ... ),*` — zero-or-more repetition over comma-separated groups.

### Bridging Tier 1 → Tier 2
Tier 1 macros can expand into `comptime` calls or `quote { ... }` blocks. This lets a syntactic macro provide clean surface syntax while delegating type-aware or row-aware code generation to Tier 2!
