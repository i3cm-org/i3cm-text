import { aspect } from "@i3cm/lib";

const templateNode = {
  attributes: { name: "name", kind: "kind", engine: "engine", output: "output", status: "status", forType: "forType" },
  files: { "{_content.filename}": "_content", "sample.json": "_texts.sample", "description.md": "_texts.description" },
  // `assets` must stay the only folder of a template node: the page `<tpl-template-files>`
  // finds it as the one child that is neither a file nor an object, because the kernel names
  // the folder's node after its translated label. A second folder breaks that choice.
  subNodes: { assets: { path: "assets", folder: true, dropType: "tpl:Asset" } },
  tabs: { renderings: { path: "renderings", columns: { state: "state", requested: "requestedAt", error: "errorId" } } },
};

const assetNode = {
  attributes: { name: "name" },
  files: { "{name}": "_content" },
};

/** Templates by kind, then status; assets as a folder, the documents waiting or failed as a tab
 *  (filled for whoever reads `tpl:Rendering`). */
export const templates = aspect("templates", {
  entry: { type: "tpl:Template", groupBy: ["kind", "status"] },
  nodes: { "tpl:Template": templateNode, "tpl:Asset": assetNode },
});

/** Runs with their documents. The progress comes from the operation `runState`: the owner of a
 *  run does not read the renderings of documents in other rooms. */
export const runs = aspect("runs", {
  entry: { type: "tpl:Run" },
  nodes: {
    "tpl:Run": {
      attributes: { filter: "filter", requested: "requestedAt", total: "total", template: "template.name" },
      tabs: { documents: { path: "renderedDocuments" } },
    },
  },
});

/** Documents waiting for their rendering or failed, by state, then error; with data and error. */
export const renderings = aspect("renderings", {
  entry: { type: "tpl:Rendering", groupBy: ["state", "errorId"] },
  nodes: {
    "tpl:Rendering": {
      attributes: { state: "state", requested: "requestedAt", attempts: "attempts", error: "errorId", template: "template.name" },
      files: { "data.json": "_texts.renderingData", "error.txt": "_texts.renderingError" },
    },
  },
});
