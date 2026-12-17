//! A reply with formulas and a diagram, for the screenshots of how they are drawn: formulas in a
//! line and on their own lines (fractions, roots, sums with their limits, an integral, a matrix,
//! cases), and a flowchart. Another with code in several languages, the last block still open,
//! for the colors of code.

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use crate::Engine;

const REPLY: &str = r#"L'aire d'un disque est $A = \pi r^2$, et la somme $\sum_{i=1}^{n} i = \frac{n(n+1)}{2}$ se vérifie par récurrence, en $O(n \log n)$ au pire.

$$
\int_0^1 x^2\,dx = \frac{1}{3}
$$

La formule quadratique :

$$
x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}
$$

Une matrice et une fonction par morceaux :

$$
A = \begin{pmatrix} 1 & 2 \\ 3 & 4 \end{pmatrix}, \quad f(x) = \begin{cases} x^2 & \text{si } x \geq 0 \\ -x & \text{sinon} \end{cases}
$$

\[
\sum_{k=0}^{\infty} \frac{x^k}{k!} = e^x, \qquad \lim_{n \to \infty} \left(1 + \frac{1}{n}\right)^n = e
\]

Le flux, de la requête à la réponse :

```mermaid
flowchart TD
    A[Message envoyé] --> B{Tour en cours ?}
    B -->|non| C[Appel du modèle]
    B -->|oui| D[File d'attente]
    D --> C
    C --> E([Réponse affichée])
```

Le même calcul en Python :

```python
def aire(r: float) -> float:
    # L'aire d'un disque de rayon r
    return 3.14159 * r ** 2

print(f"aire = {aire(2.0)}", "cm2")
```

Et en ligne, \(\alpha + \beta = \gamma\) avec $\vec{v} \cdot \hat{n} = 0$."#;

pub(super) fn formulas(engine: &Engine) {
    let meta = engine.create();
    engine.rename(&meta.id, "Formules et diagramme".into());
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(
                Kind::User,
                "Montre-moi quelques formules et le flux d'un tour.",
            ),
            NewMsg::new(Kind::Agent, REPLY),
        ],
    );
}

const CODE: &str = r##"En Rust, avec un type, une macro et un commentaire :

```rust
/// A point on the page.
struct Point { x: f32, y: f32 }

fn far(points: &[Point], limit: f32) -> usize {
    // Those past the limit, as a count.
    let n = points.iter().filter(|p| p.x > limit as f32).count();
    println!("{n} points past {}", 0x2a);
    n
}
```

En TypeScript :

```ts
interface User { name: string; age: number }
const greet = (u: User): string => `Hello, ${u.name}`;
if (typeof u === "object" && u instanceof Object) { greet(u); }
```

Le changement :

```diff
--- a/config.yml
+++ b/config.yml
-theme: dark
+theme: custom
```

La configuration :

```yaml
theme: custom
colors:
  background: "#2e3440"
  accent: 42
```

Les réglages, en TOML :

```toml
[dictation]
model = "handy-computer/canary-180m-flash-gguf"
keep = 15
```

En PowerShell :

```powershell
$files = Get-ChildItem -Path . -Filter "*.rs" | Where-Object { $_.Length -gt 1024 }
Write-Host "Found $($files.Count) files"
```

Et l'image :

```dockerfile
FROM rust:1.95 AS build
RUN cargo build --release --workspace
```

Et un bloc encore en cours d'écriture :

```python
def aire(r: float) -> float:
    return 3.14159 * r ** 2
"##;

pub(super) fn code(engine: &Engine) {
    let meta = engine.create();
    engine.rename(&meta.id, "Couleurs du code".into());
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(Kind::User, "Montre-moi du code dans quelques langues."),
            NewMsg::new(Kind::Agent, CODE),
        ],
    );
}
