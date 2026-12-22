# gmaps_scan_ai

An AI engine's answer to a prompt, as [`gmaps_scan_core::ai::Ask`] asks it, answered as a
[`gmaps_scan_core::ai::Said`]: its text, the businesses the engine itself names, the sources it cites. Who answers is
[`Config`]'s, and nothing else names it.

- **DataForSEO**, live, one task a request: ChatGPT's and Gemini's scrapers, Perplexity's `sonar` (its answer read to
  [`MAX_OUTPUT_TOKENS`], what bounds its price), and Google's AI Mode and the AI Overview over its results, on mobile.
  An AI Overview Google does not show is an answer naming no one.

A refusal is a [`gmaps_scan_core::ask::Refused`]: of this ask alone, or of the run until a person fixes it (an
account, a balance, an answer that no longer reads). Never an answer.
