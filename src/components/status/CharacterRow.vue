<script setup lang="ts">
import {
    CircleAlertIcon,
    CircleCheckIcon,
    CircleDashedIcon,
    ClockIcon,
} from '@lucide/vue';
import { computed } from 'vue';
import { Badge } from '@/components/ui/badge';
import { ago, foreverWorld, splitKey } from '@/lib/format';
import { trans } from '@/lib/i18n';
import type { CharacterStatus } from '@/types';

const props = defineProps<{
    character: CharacterStatus;
}>();

const who = computed(() => splitKey(props.character.key));

const place = computed(
    () => who.value.realm ?? foreverWorld(props.character.ruleset, props.character.server),
);

const RESULTS = {
    sent: { icon: CircleCheckIcon, tone: 'text-emerald-400', text: () => trans('Sent') },
    already_there: { icon: CircleCheckIcon, tone: 'text-emerald-400', text: () => trans('Up to date') },
    retry: { icon: ClockIcon, tone: 'text-gold', text: () => trans('Will try again') },
    claimed: { icon: CircleAlertIcon, tone: 'text-wanted', text: () => trans('Not synced') },
    rejected: { icon: CircleAlertIcon, tone: 'text-wanted', text: () => trans('Not synced') },
    error: { icon: CircleAlertIcon, tone: 'text-wanted', text: () => trans('Not synced') },
} as const;

const result = computed(() =>
    props.character.result ? RESULTS[props.character.result.outcome] : null,
);
</script>

<template>
    <li class="flex items-start gap-3 py-2.5">
        <component
            :is="result?.icon ?? CircleDashedIcon"
            class="mt-0.5 size-4 shrink-0"
            :class="result?.tone ?? 'text-muted-foreground'"
        />
        <div class="flex min-w-0 flex-1 flex-col gap-0.5">
            <div class="flex items-center gap-2">
                <span class="truncate font-heading font-semibold tracking-wide">
                    {{ who.name }}
                </span>
                <span v-if="place" class="text-xs text-muted-foreground">
                    {{ place }}
                </span>
                <Badge
                    v-if="character.last_played"
                    variant="outline"
                    class="rounded-none border-gold/40 text-[0.65rem] text-gold uppercase"
                >
                    {{ $t('Played last') }}
                </Badge>
            </div>
            <span class="text-xs text-muted-foreground">
                <template v-if="character.result">
                    {{ result?.text() }} {{ ago(character.result.at) }}
                    <template v-if="character.result.records">
                        ·
                        {{ $t(':count records', { count: character.result.records }) }}
                    </template>
                    <template v-if="character.result.screenshots">
                        ·
                        {{ $t(':count screenshots', { count: character.result.screenshots }) }}
                    </template>
                </template>
                <template v-else>{{ $t('Nothing sent yet') }}</template>
            </span>
            <span
                v-if="character.result?.message"
                class="text-xs"
                :class="result?.tone"
            >
                {{ character.result.message }}
            </span>
        </div>
    </li>
</template>
