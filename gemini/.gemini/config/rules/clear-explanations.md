# Clear Explanations

When explaining a bug, fix, code change, or review feedback:

- **Lead with the plain-language story** before citing file paths, symbol names, or commit hashes.
- **Use a short numbered sequence** when explaining cause and effect (e.g., 1. Original behavior → 2. What broke → 3. Why the previous attempt failed → 4. What changed now).
- **Explain the core mechanism in one concrete contrast** (what was coupled/wrong vs. what is separated/fixed now) instead of listing raw implementation details inline.
- **Include short supporting code snippets** (e.g., before/after) right after the plain-language summary so the code change is concrete and easy to verify.
- **Keep verification and side notes separate** at the end so they do not interrupt the main explanation.
