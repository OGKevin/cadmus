import assert from "node:assert/strict";
import test from "node:test";
import { mergeMessages } from "../i18n/merge.ts";

test("empty translations keep the English message at every depth", () => {
  const base = {
    menu: { title: "Menu", items: ["First", "Second"] },
    plain: "English",
  };
  const override = {
    menu: { title: "", items: [], extra: "Extra" },
    plain: "",
    added: "Added",
  };

  assert.deepEqual(mergeMessages(base, override), {
    menu: { title: "Menu", items: [], extra: "Extra" },
    plain: "English",
    added: "Added",
  });
});

test("non-empty translations override the base message", () => {
  assert.deepEqual(
    mergeMessages(
      { guide: { title: "Cadmus docs" } },
      { guide: { title: "Documentation Cadmus" } },
    ),
    { guide: { title: "Documentation Cadmus" } },
  );
});

test("missing nested objects keep every English message", () => {
  assert.deepEqual(
    mergeMessages(
      {
        guide: {
          title: "Cadmus docs",
          sections: {
            userGuide: "User guide",
            investigations: "Investigations",
          },
        },
        footer: { poweredBy: "English footer" },
      },
      { guide: { title: "Documentation Cadmus" } },
    ),
    {
      guide: {
        title: "Documentation Cadmus",
        sections: { userGuide: "User guide", investigations: "Investigations" },
      },
      footer: { poweredBy: "English footer" },
    },
  );
});
