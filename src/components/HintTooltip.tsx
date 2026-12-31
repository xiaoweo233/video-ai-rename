// Hover/focus tooltip used for feature descriptions so they stay hidden until needed.
import { Tooltip } from "nsh-ui";

export function HintTooltip(props: { text: string }) {
  return <Tooltip labelClass="max-w-[280px]">{props.text}</Tooltip>;
}
