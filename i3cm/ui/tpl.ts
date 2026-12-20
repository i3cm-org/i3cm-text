// Entry of the module's browser code: the frame imports modules/tpl/tpl.js. Each component is a
// class in a file of its own; only this file defines the tags.
import { ConfigElement } from "./config.ts";
import { FailedListElement } from "./failed-list.ts";
import { ResolveElement } from "./resolve.ts";
import { RunProgressElement } from "./run-progress.ts";
import { StateElement } from "./state.ts";
import { TemplateFilesElement } from "./template-files.ts";
import { TemplateListElement } from "./template-list.ts";

customElements.define("tpl-template-list", TemplateListElement);
customElements.define("tpl-template-files", TemplateFilesElement);
customElements.define("tpl-failed-list", FailedListElement);
customElements.define("tpl-resolve", ResolveElement);
customElements.define("tpl-run-progress", RunProgressElement);
customElements.define("tpl-state", StateElement);
customElements.define("tpl-config", ConfigElement);
