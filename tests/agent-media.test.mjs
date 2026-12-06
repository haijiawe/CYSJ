import assert from "node:assert/strict";
import {
  imageRefsFromObservation,
  imageRefsFromText,
  resolveImageSrc,
  stripImageTokens,
} from "../web/assets/agent-media.js";

const local = "media/images/6e49520b-85dc-40d3-ad95-0f96f783700c.png";
const localAbs = "/media/images/6e49520b-85dc-40d3-ad95-0f96f783700c.png";
const remote = "https://example.com/generated/cat.png?x=1";

assert.deepEqual(imageRefsFromText(`生成好了：${local}\n再来一张 ${localAbs}`), [
  local,
  localAbs,
]);
assert.deepEqual(imageRefsFromText(`![橘猫](${local})`), [local]);
assert.deepEqual(imageRefsFromText(remote), [remote]);
assert.deepEqual(
  imageRefsFromObservation({
    url: local,
    bytes: 123,
    nested: { image_url: remote },
  }),
  [local, remote],
);
assert.deepEqual(imageRefsFromObservation(JSON.stringify({ url: local })), [local]);
assert.deepEqual(imageRefsFromObservation({ url: "not an image" }), []);
assert.equal(stripImageTokens(`前文 ${local}\n后文`), "前文\n后文");
assert.equal(stripImageTokens(`![图](${local})`), "");
assert.equal(resolveImageSrc(local, (path) => `/api/${path}?token=t`), `/api/${local}?token=t`);
assert.equal(resolveImageSrc(remote, () => "/unused"), remote);

console.log("agent media tests passed");
