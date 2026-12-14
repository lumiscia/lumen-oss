---
"@lumiscia/lumen-preview": patch
---

Native image and video renders now share GPU setup and cleanup. Server checks build the media store only when timing expressions read uploaded files and scan fonts only when a composition asks for them.
