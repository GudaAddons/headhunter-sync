<script setup lang="ts">
import { computed } from 'vue';
import { Checkbox } from '@/components/ui/checkbox';
import { Label } from '@/components/ui/label';
import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
    SelectValue,
} from '@/components/ui/select';
import { clientLabel, folderName } from '@/lib/format';
import { trans } from '@/lib/i18n';
import type { InstallSettings, InstallStatus } from '@/types';

const props = defineProps<{
    install: InstallStatus;
}>();

const options = defineModel<InstallSettings>({ required: true });

const AUTO = 'auto';

const regions = computed(() => [
    { value: 'us', label: trans('Americas & Oceania') },
    { value: 'eu', label: trans('Europe') },
    { value: 'kr', label: trans('Korea') },
    { value: 'tw', label: trans('Taiwan') },
    { value: 'cn', label: trans('China') },
]);

const realmTypes = computed(() => [
    { value: 'pvp', label: trans('PvP') },
    { value: 'pve', label: trans('PvE') },
    { value: 'roleplay', label: trans('Roleplay') },
    { value: 'rppvp', label: trans('RP-PvP') },
    { value: 'hardcore', label: trans('Hardcore') },
]);

const region = computed({
    get: () => options.value.region ?? AUTO,
    set: (value: string) => {
        options.value = { ...options.value, region: value === AUTO ? null : value };
    },
});

const world = computed({
    get: () => options.value.world ?? AUTO,
    set: (value: string) => {
        options.value = { ...options.value, world: value === AUTO ? null : value };
    },
});
</script>

<template>
    <article class="flex flex-col gap-3 rounded-md border border-border bg-black/20 p-4">
        <Label class="flex items-center gap-2.5">
            <Checkbox
                :model-value="options.enabled"
                @update:model-value="(v) => (options = { ...options, enabled: v === true })"
            />
            <span class="font-heading tracking-wide text-gold uppercase">
                {{ clientLabel(install.client) }}
            </span>
            <span class="truncate text-xs font-normal text-muted-foreground">
                {{ folderName(install.path) }}
            </span>
        </Label>
        <div class="grid gap-3 sm:grid-cols-2">
            <div class="grid gap-1">
                <span class="text-xs text-muted-foreground">{{ $t('Region') }}</span>
                <Select v-model="region" :disabled="!options.enabled">
                    <SelectTrigger class="w-full bg-card/85" :aria-label="$t('Region')">
                        <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                        <SelectItem :value="AUTO">
                            {{ $t('From the game') }}
                        </SelectItem>
                        <SelectItem
                            v-for="option in regions"
                            :key="option.value"
                            :value="option.value"
                        >
                            {{ option.label }}
                        </SelectItem>
                    </SelectContent>
                </Select>
            </div>
            <div v-if="install.client === 'forever'" class="grid gap-1">
                <span class="text-xs text-muted-foreground">{{ $t('World') }}</span>
                <Select v-model="world" :disabled="!options.enabled">
                    <SelectTrigger class="w-full bg-card/85" :aria-label="$t('World')">
                        <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                        <SelectItem :value="AUTO">
                            {{ $t('From the game') }}
                        </SelectItem>
                        <SelectItem
                            v-for="option in realmTypes"
                            :key="option.value"
                            :value="option.value"
                        >
                            {{ option.label }}
                        </SelectItem>
                    </SelectContent>
                </Select>
                <span class="text-xs text-muted-foreground">
                    {{ $t('Only used when the addon cannot tell the world') }}
                </span>
            </div>
        </div>
    </article>
</template>
