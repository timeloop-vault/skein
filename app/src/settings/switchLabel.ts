// A switch is named by its row label or card heading through aria-labelledby,
// not through a `<label for>`: a label element would make a click on the text
// toggle the switch (#1058). This is the one place that derives the label id.

export const switchLabelId = (switchId: string): string => `${switchId}-label`;
