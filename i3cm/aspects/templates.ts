import { aspect } from "@i3cm/lib";

const templateNode = {
  attributes: { name: "name", kind: "kind", engine: "engine", output: "output", status: "status", forType: "forType" },
  files: { "{_content.filename}": "_content", "sample.json": "_texts.sample", "description.md": "_texts.description" },
  subNodes: { assets: { path: "assets", folder: true, dropType: "tpl:Asset" } },
  tabs: { jobs: { path: "jobs", columns: { state: "state", requested: "requestedAt", title: "title", error: "errorId" } } },
};

const assetNode = {
  attributes: { name: "name" },
  files: { "{name}": "_content" },
};

/** Templates by kind, then status; assets as a folder, the jobs as a tab. */
export const templates = aspect("templates", {
  entry: { type: "tpl:Template", groupBy: ["kind", "status"] },
  nodes: { "tpl:Template": templateNode, "tpl:Asset": assetNode },
});

/** Jobs by state; the failed ones with their error. */
export const jobs = aspect("jobs", {
  entry: { type: "tpl:Job", groupBy: ["state"] },
  nodes: {
    "tpl:Job": {
      attributes: { title: "title", state: "state", requested: "requestedAt", attempts: "attempts", error: "errorId", template: "template.name" },
      files: { "data.json": "_texts.data", "error.txt": "_texts.error" },
      tabs: { subjects: { path: "subjects" } },
    },
  },
});
