---
"@lumiscia/lumen-preview": patch
---

Stop decoding ahead past what the preview's video frame cache can hold, so a small cache no longer decodes upcoming frames that evict each other and have to be decoded again.
