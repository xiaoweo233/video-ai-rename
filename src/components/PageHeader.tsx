// Consistent page heading: title, one-line description and trailing actions.

import { Text, View } from "nsh";

export function PageHeader(props: { title: string; description?: string; children?: any }) {
  return (
    <View class="flex-row items-start justify-between gap-4 border-b border-border pb-4 flex-wrap">
      <View class="flex-1 min-w-56 gap-1">
        <Text class="text-2xl font-semibold text-foreground">{props.title}</Text>
        <If when={props.description}>
          <Text class="text-sm text-muted-foreground">{props.description}</Text>
        </If>
      </View>
      <View class="flex-row items-center justify-end gap-2 flex-wrap ml-auto max-w-full">{props.children}</View>
    </View>
  );
}
