import { Monitor, TrainFront, TrainTrack, TreePine, Signpost } from '@lucide/vue'
import { defineAsyncComponent, type Component } from 'vue'
import type { MessageKey } from '../i18n'
import { createEyeCandy, createRail, createSign, createTrain, type ContentEntry } from './projects'

interface ContentType {
  kind: string
  section: string
  label: MessageKey
  heading: MessageKey
  hint: MessageKey
  icon: Component
}

interface EditableContentType extends ContentType {
  status: 'editable'
  editor: Component
  editorHint: MessageKey
  emptyTitle: MessageKey
  emptyHint: MessageKey
  createLabel: MessageKey
  createAction: MessageKey
  nameLabel: MessageKey
  namePlaceholder: MessageKey
  create: (projectPath: string, name: string) => Promise<ContentEntry>
  deletable: boolean
}

export const loadDefaultContentEditor = () => import('../components/TrainEditor.vue')

export const contentTypes = [
  {
    kind: 'train', section: 'trains', status: 'editable',
    label: 'trains', heading: 'trainsHeading', hint: 'trainTypeHint', icon: TrainFront,
    editor: defineAsyncComponent(loadDefaultContentEditor), editorHint: 'trainEditorHint',
    emptyTitle: 'noTrains', emptyHint: 'noTrainsHint',
    createLabel: 'newTrain', createAction: 'createTrain', nameLabel: 'trainName',
    namePlaceholder: 'trainNamePlaceholder', create: createTrain, deletable: false,
  },
  {
    kind: 'rail', section: 'rails', status: 'editable',
    label: 'rails', heading: 'rails', hint: 'railTypeHint', icon: TrainTrack,
    editor: defineAsyncComponent(() => import('../components/RailEditor.vue')), editorHint: 'railEditorHint',
    emptyTitle: 'noContent', emptyHint: 'railEmpty',
    createLabel: 'newRail', createAction: 'createRail', nameLabel: 'railName',
    namePlaceholder: 'railNamePlaceholder', create: createRail, deletable: true,
  },
  {
    kind: 'eye_candy', section: 'objects', status: 'editable',
    label: 'decorativeObjects', heading: 'decorativeObjects', hint: 'objectTypeHint', icon: TreePine,
    editor: defineAsyncComponent(() => import('../components/EyeCandyEditor.vue')), editorHint: 'eyeCandyEditorHint',
    emptyTitle: 'noEyeCandy', emptyHint: 'eyeCandyEmpty',
    createLabel: 'newEyeCandy', createAction: 'createEyeCandy', nameLabel: 'eyeCandyName',
    namePlaceholder: 'eyeCandyNamePlaceholder', create: createEyeCandy, deletable: false,
  },
  {
    kind: 'sign', section: 'signs', status: 'editable',
    label: 'signs', heading: 'signs', hint: 'signHint', icon: Signpost,
    editor: defineAsyncComponent(() => import('../components/SignEditor.vue')), editorHint: 'signHint',
    emptyTitle: 'noContent', emptyHint: 'signEmpty',
    createLabel: 'newSign', createAction: 'createSign', nameLabel: 'signName',
    namePlaceholder: 'signPlaceholder', create: createSign, deletable: true,
  },
  {
    kind: 'pids', section: 'pids', status: 'planned',
    label: 'pids', heading: 'pids', hint: 'pidsTypeHint', icon: Monitor,
  },
] as const satisfies readonly (EditableContentType | (ContentType & { status: 'planned' }))[]

type RegisteredContent = typeof contentTypes[number]
export type EditableContent = Extract<RegisteredContent, { status: 'editable' }>
export type ContentSection = RegisteredContent['section']
export const [defaultContent] = contentTypes

export function contentTypeForKind(kind?: string): RegisteredContent {
  return contentTypes.find(type => type.kind === kind) ?? defaultContent
}
