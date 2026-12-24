export interface UiNode {
  class: string;
  resourceId: string;
  text: string;
  contentDesc: string;
  package: string;
  bounds: [number, number, number, number];
  clickable: boolean;
  enabled: boolean;
  focused: boolean;
  checked: boolean;
  scrollable: boolean;
  children: UiNode[];
}

export interface TreeNode extends Omit<UiNode, "children"> {
  id: string;
  children: TreeNode[];
}

export interface TreeRow {
  node: TreeNode;
  depth: number;
}

export interface UiScreen {
  src: string;
  width: number;
  height: number;
}

export interface UiSnapshot {
  roots: UiNode[];
  screen: UiScreen | null;
}
