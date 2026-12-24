import { aspect } from "@i3cm/lib";

const templateNode = {
  attributes: { name: "name", kind: "kind", forType: "forType", purpose: "purpose", current: "current.number" },
  // the editions of the series, each with its file, texts and assets
  subNodes: { editions: { path: "editions", folder: true } },
  tabs: { renderings: { path: "renderings", columns: { requested: "requestedAt", worker: "worker", edition: "edition.number" } } },
};

const editionNode = {
  attributes: {
    number: "number", proof: "proof", engine: "engine", output: "output", locale: "locale",
    pdfStandard: "pdfStandard", eInvoice: "eInvoice", titlePattern: "titlePattern",
  },
  files: { "{_content.filename}": "_content", "sample.json": "_texts.sample", "description.md": "_texts.description" },
  // `assets` must stay the only folder of an edition node: the page `<tpl-template-files>`
  // finds it as the one child that is neither a file nor an object, because the kernel names
  // the folder's node after its translated label. A second folder breaks that choice.
  subNodes: { assets: { path: "assets", folder: true, dropType: "tpl:Asset" } },
};

const assetNode = {
  attributes: { name: "name" },
  files: { "{name}": "_content" },
};

/** Series by kind, with their editions; the file and the assets hang at an edition (writable
 *  while it is a draft), the documents waiting as a tab (filled for whoever reads
 *  `tpl:Rendering`). */
export const templates = aspect("templates", {
  entry: { type: "tpl:Template", groupBy: ["kind"] },
  nodes: { "tpl:Template": templateNode, "tpl:Edition": editionNode, "tpl:Asset": assetNode },
});

/** Runs with their documents. The progress comes from the operation `runState`: the owner of a
 *  run does not read the renderings of documents in other rooms. */
export const runs = aspect("runs", {
  entry: { type: "tpl:Run" },
  nodes: {
    "tpl:Run": {
      attributes: { requested: "requestedAt", total: "total", created: "created", template: "template.name", edition: "edition.number" },
      tabs: { documents: { path: "runRenderings" } },
    },
  },
});

/** Documents waiting for their rendering, by worker; with data and the text of a refusal. The
 *  failed ones, with the kernel's failure, are on the page "Handle failed documents". */
export const renderings = aspect("renderings", {
  entry: { type: "tpl:Rendering", groupBy: ["worker"] },
  nodes: {
    "tpl:Rendering": {
      attributes: { requested: "requestedAt", worker: "worker", rejected: "rejectedWith", template: "template.name", edition: "edition.number" },
      files: { "data.json": "_texts.renderingData", "rejected.txt": "_texts.rejectedDetail" },
    },
  },
});
