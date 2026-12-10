import { describe, expect, it } from "vitest";
import { panelInstance, panelWidthClass } from "../panels/label";

describe("panel page helpers", () => {
  it("reads the instance from the window label", () => {
    expect(panelInstance("panel-arc.clock-2")).toBe("arc.clock-2");
    expect(panelInstance("dock")).toBe("dock");
  });

  it("uses the narrow width only for the Clock", () => {
    expect(panelWidthClass("arc.clock")).toBe("is-narrow");
    expect(panelWidthClass("arc.media")).toBe("is-regular");
  });
});
