import { useTranslation } from 'react-i18next'
import { t } from '@/i18n'
import { useEffect, useImperativeHandle, useRef, useState, type Ref } from 'react'
import { createPortal } from 'react-dom'
import { EditorContent, useEditor, useEditorState } from '@tiptap/react'
import { DOMParser as ProseMirrorDOMParser } from '@tiptap/pm/model'
import { EditorState, Selection } from '@tiptap/pm/state'
import { HugeiconsIcon } from '@hugeicons/react'
import { MoreHorizontalIcon } from '@hugeicons/core-free-icons'
import { FailureBoundary } from '@/components/failure-boundary'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/icon-button'
import type { DraftAttachmentSummary, InlineImage } from '@/generated/accounts'
import { reportFailureTo } from '@/lib/report-failure'
import { ComposeAi, type ComposeAiProps } from './ai/compose-ai-layer'
import { InlineImageController } from './inline-image'
import { splitSignatureHtml } from './draft-html'
import { htmlSourceToMailHtml, mailEditorOptions, markdownToMailHtml } from './mail-body-editor-schema'
import { MailFormatToolbar, type MailFormatToolbarHandle } from './mail-format-toolbar'
import { expandReplyQuote, ReplyQuoteFold, replyQuoteFoldKey } from './reply-quote-fold'
import { hasFilledMarks, type ActiveVariable, type VariableHost } from './template-variable-node'
import { VariablePopover } from './variable-ui'
import './mail-body-editor.css'

export type MailBodySelection = { from: number; to: number }
/** How long a value the core filled in stays highlighted; matches the CSS animation. */
const FILLED_HIGHLIGHT_MS = 1600
/** Where a drop on the body would land: a document position and the caret to draw there (viewport pixels). */
export type MailBodyDropTarget = { position: number; caret: { left: number; top: number; height: number } }
type BodyMode = 'visual' | 'markdown' | 'html'
const BODY_MODES: BodyMode[] = ['visual', 'markdown', 'html']
export type MailBodyEditorHandle = {
  focus: (position?: 'start' | 'end') => void
  getSelection: () => MailBodySelection | null
  setSelection: (selection: MailBodySelection) => void
  /** Inserts the images at `at` (a document position) or the cursor, in order, and leaves the cursor after the last one. */
  insertInlineImages: (images: readonly InlineImage[], at?: number) => void
  /** The drop target under a viewport point, or `null` when the point is not over the editable body. */
  dropTargetAt: (point: { x: number; y: number }) => MailBodyDropTarget | null
  /** Selects the first template variable still waiting for a value and opens its fill-in box. */
  focusPendingVariable: () => boolean
}

type MailBodyEditorProps = {
  /** HTML returned by the core, which has already applied the outgoing whitelist. */
  value: string
  onChange: (html: string) => void
  readOnly?: boolean
  editorRef?: Ref<MailBodyEditorHandle>
  /** The draft's attachments, to resolve `cid:` references, and the host call that renders one. */
  inlineImages?: { attachments: readonly DraftAttachmentSummary[]; loadPreview: (attachmentId: string) => Promise<ArrayBuffer> }
  /** Shows the image button when set. */
  onInsertImage?: () => void
  /** Image files found on the clipboard; the host stores them and inserts the nodes. */
  onPasteImages?: (files: File[]) => void
  /** Fold the quoted original of a reply (display only); read when the editor starts. */
  foldReplyQuote?: boolean
  /** Writing help (ai-chat-ui.md 5.3); absent where the host offers none. */
  ai?: Omit<ComposeAiProps, 'editor' | 'readOnly' | 'toolbarSlot'>
}

/** A host-independent editor. Draft revisions, saving and sending live outside. */
export default function MailBodyEditor({ value, onChange, readOnly = false, editorRef, inlineImages, onInsertImage, onPasteImages, foldReplyQuote = false, ai }: MailBodyEditorProps) {
  const { i18n } = useTranslation('composer')
  const [aiSlot, setAiSlot] = useState<HTMLDivElement | null>(null)
  const root = useRef<HTMLDivElement>(null)
  const toolbarRef = useRef<MailFormatToolbarHandle>(null)
  const sourceRef = useRef<HTMLTextAreaElement>(null)
  const [mode, setMode] = useState<BodyMode>('visual')
  const [source, setSource] = useState('')
  const signatureRef = useRef('')
  const pasteImages = useRef(onPasteImages)
  useEffect(() => { pasteImages.current = onPasteImages }, [onPasteImages])
  const [images] = useState(() => new InlineImageController())
  if (inlineImages) images.setLoader(inlineImages.loadPreview)
  // Synchronous so the first paint already knows which images exist.
  images.update(inlineImages?.attachments ?? [])
  useEffect(() => {
    images.attach()
    return () => images.detach()
  }, [images])
  // The editor starts once; whether it folds is decided then.
  const [foldQuote] = useState(foldReplyQuote)
  // Variables a template left waiting (no recipient yet): picking one opens a small fill-in box.
  const [activeVariable, setActiveVariable] = useState<ActiveVariable | null>(null)
  const [variableHost] = useState<VariableHost>(() => ({ mode: 'draft', onActivate: (active) => setActiveVariable(active) }))
  const options = mailEditorOptions(images, variableHost)
  const editor = useEditor({
    ...options,
    extensions: [...(options.extensions ?? []), ReplyQuoteFold.configure({ enabled: foldQuote })],
    content: value,
    editable: !readOnly,
    autofocus: false,
    // Tiptap's hook updates callbacks without recreating the editor.
    onUpdate: ({ editor: current }) => onChange(current.getHTML()),
    editorProps: {
      ...options.editorProps,
      handlePaste(view, event) {
        const files = Array.from(event.clipboardData?.files ?? []).filter((file) => file.type.startsWith('image/'))
        if (!view.editable || files.length === 0 || !pasteImages.current) return false
        event.preventDefault()
        pasteImages.current(files)
        return true
      },
      handleKeyDown(view, event) {
        if (event.isComposing || !view.editable) return false
        if ((event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 'a') {
          // Select everything the user wrote, but leave the signature block out:
          // deleting a whole draft should not mean re-adding the signature.
          const ranges: Array<{ from: number; to: number }> = []
          editor.state.doc.descendants((node, position) => {
            if (node.type.name === 'signatureBlock' || node.type.name === 'sourceSignatureBlock') {
              ranges.push({ from: position, to: position + node.nodeSize })
              return false
            }
            return ranges.length === 0
          })
          if (ranges.length === 0) return false
          const first = ranges[0]
          const selection = first.from > 1
            ? { from: 0, to: first.from - 1 }
            : { from: first.to, to: editor.state.doc.content.size }
          event.preventDefault()
          editor.commands.setTextSelection(selection)
          return true
        }
        if ((event.metaKey || event.ctrlKey) && !event.altKey && event.key.toLowerCase() === 'k') {
          event.preventDefault()
          toolbarRef.current?.openLink()
          return true
        }
        return false
      },
      handleDOMEvents: {
        click(view, event) {
          const anchor = event.target instanceof Element ? event.target.closest('a') : null
          if (!anchor || !view.dom.contains(anchor)) return false
          // This also blocks navigation for locked (read-only) drafts.
          event.preventDefault()
          if (view.editable && editor) {
            const position = view.posAtDOM(anchor, 0)
            editor.commands.setTextSelection(position)
            toolbarRef.current?.openLink()
          }
          return true
        },
        auxclick(view, event) {
          const anchor = event.target instanceof Element ? event.target.closest('a') : null
          if (!anchor || !view.dom.contains(anchor)) return false
          event.preventDefault()
          return true
        },
      },
    },
  })
  const sourceToHtml = (text: string, from: Exclude<BodyMode, 'visual'>) => {
    const rendered = from === 'markdown' ? markdownToMailHtml(text) : htmlSourceToMailHtml(text)
    return signatureRef.current ? `${rendered}${signatureRef.current}` : rendered
  }

  const switchMode = (next: BodyMode) => {
    if (next === mode) return
    if (mode !== 'visual') {
      const converted = sourceToHtml(source, mode)
      // Markdown drops an empty leading paragraph. Without a caret line in
      // front of the signature, returning to the visual editor puts the text
      // right under the toolbar and leaves nowhere to start typing.
      const html = splitSignatureHtml(converted).body.trim() ? converted : `<p></p>${converted}`
      onChange(html)
      if (editor && !editor.isDestroyed) {
        editor.commands.setContent(html, { emitUpdate: false })
        editor.commands.setTextSelection(1)
        editor.view.focus()
      }
    } else {
      const current = editor && !editor.isDestroyed ? editor.getHTML() : value
      const split = splitSignatureHtml(current)
      signatureRef.current = split.signature
      if (next === 'markdown' && editor && !editor.isDestroyed) {
        editor.commands.setContent(split.body, { emitUpdate: false })
        setSource(editor.getMarkdown())
        editor.commands.setContent(current, { emitUpdate: false })
      } else {
        setSource(split.body)
      }
    }
    setMode(next)
  }

  const quoteWidget = useEditorState({
    editor,
    selector: ({ editor: current }) => current && !current.isDestroyed
      // ProseMirror owns this element's place in the document; React only renders the button inside it.
      ? (replyQuoteFoldKey.getState(current.state) != null ? current.storage.mailReplyQuoteFold?.widget ?? null : null)
      : null,
  })

  useImperativeHandle(editorRef, () => ({
    focus: (position) => {
      if (mode !== 'visual') {
        sourceRef.current?.focus()
        return
      }
      if (!editor || editor.isDestroyed) return
      if (position) editor.commands.setTextSelection((position === 'start' ? Selection.atStart(editor.state.doc) : Selection.atEnd(editor.state.doc)).from)
      editor.view.focus()
    },
    getSelection: () => editor && !editor.isDestroyed ? { from: editor.state.selection.from, to: editor.state.selection.to } : null,
    setSelection: (selection) => { if (editor && !editor.isDestroyed) editor.commands.setTextSelection(selection) },
    insertInlineImages: (inserted, at) => {
      if (!editor || editor.isDestroyed || !editor.isEditable || inserted.length === 0) return
      const nodes = inserted.map((image) => ({ type: 'inlineImage', attrs: { cid: image.contentId, alt: image.fileName } }))
      // Saving in between may have changed the document; a position past its end goes to the end.
      if (at === undefined) editor.chain().focus().insertContent(nodes).run()
      else editor.chain().focus().insertContentAt(Math.max(0, Math.min(at, editor.state.doc.content.size)), nodes).run()
    },
    focusPendingVariable: () => {
      if (!editor || editor.isDestroyed || !editor.isEditable) return false
      editor.commands.setTextSelection(0)
      editor.view.focus()
      return editor.commands.selectNextTemplateVariable()
    },
    dropTargetAt: (point) => {
      if (!editor || editor.isDestroyed || !editor.isEditable) return null
      const surface = root.current?.querySelector('.mail-body-surface')
      const box = surface?.getBoundingClientRect()
      if (!box || point.x < box.left || point.x > box.right || point.y < box.top || point.y > box.bottom) return null
      const view = editor.view
      // Below the last line (or anywhere the view has no text) the images go at the end.
      const position = view.posAtCoords({ left: point.x, top: point.y })?.pos ?? Selection.atEnd(editor.state.doc).from
      try {
        const coords = view.coordsAtPos(position)
        return { position, caret: { left: coords.left, top: coords.top, height: Math.max(coords.bottom - coords.top, 16) } }
      } catch {
        return null
      }
    },
  }), [editor, mode])

  useEffect(() => {
    // EditorContent is briefly detached by StrictMode/Suspense. Focus only the
    // final mounted view, and cancel retired instances' pending work. Unlike the
    // built-in autofocus this never steals focus from a popup opened meanwhile.
    const frame = requestAnimationFrame(() => {
      if (editor && !editor.isDestroyed && editor.isEditable && editor.view.dom.isConnected && !toolbarRef.current?.hasPopup()) editor.view.focus()
    })
    return () => cancelAnimationFrame(frame)
  }, [editor])

  useEffect(() => {
    if (!editor || editor.isDestroyed) return
    editor.setEditable(!readOnly, false)
    editor.view.dom.setAttribute('aria-readonly', String(readOnly))
  }, [editor, readOnly])

  useEffect(() => {
    if (editor && !editor.isDestroyed) editor.view.dom.setAttribute('aria-label', t('composer:field.body'))
  }, [editor, i18n.resolvedLanguage])

  useEffect(() => {
    if (!editor || editor.isDestroyed || editor.getHTML() === value) return
    const template = document.createElement('template')
    template.innerHTML = value
    const incoming = ProseMirrorDOMParser.fromSchema(editor.schema).parse(template.content, { preserveWhitespace: 'full' })
    // The core may canonicalize equivalent tags (b/strong, i/em). A successful
    // autosave must not move the cursor, break IME input, or erase undo history.
    if (!incoming.eq(editor.state.doc)) {
      editor.commands.setContent(incoming.toJSON(), { emitUpdate: false })
      // Reinitializing the plugins clears history as well as stored marks. A
      // conflict reload must not let Undo resurrect discarded local changes.
      editor.view.updateState(EditorState.create({
        doc: incoming,
        plugins: editor.state.plugins,
        selection: Selection.atStart(incoming),
      }))
      // Let toolbar subscribers observe the reset, without producing an edit.
      editor.view.dispatch(editor.state.tr.setMeta('addToHistory', false))
    }
  }, [editor, value])

  // A value the core just filled in shows a short highlight (CSS), then the mark goes so it is not saved again.
  useEffect(() => {
    if (!editor || editor.isDestroyed || !hasFilledMarks(editor.state.doc)) return
    const timer = setTimeout(() => {
      if (editor.isDestroyed || !editor.isEditable) return
      const type = editor.schema.marks.filledVariable
      editor.view.dispatch(editor.state.tr.removeMark(0, editor.state.doc.content.size, type).setMeta('addToHistory', false))
    }, FILLED_HIGHLIGHT_MS)
    return () => clearTimeout(timer)
  }, [editor, value])

  return (
    <div ref={root} className="mail-body-editor">
      {!readOnly && (
        <div className="mail-source-modes" role="group" aria-label={t('composer:sourceMode.label')}>
          {BODY_MODES.map((value) => (
            <button
              key={value}
              type="button"
              aria-pressed={mode === value}
              onClick={() => switchMode(value)}
              className={mode === value ? 'is-active' : undefined}
            >
              {t(`composer:sourceMode.${value}`)}
            </button>
          ))}
        </div>
      )}
      {mode === 'visual' ? (
        <>
          <MailFormatToolbar
            editor={editor}
            preset="full"
            readOnly={readOnly}
            onInsertImage={onInsertImage}
            leadingSlot={ai ? <div ref={setAiSlot} className="mail-format-group mail-ai-slot" /> : undefined}
            toolbarRef={toolbarRef}
          />
          <EditorContent editor={editor} className="mail-body-surface" />
        </>
      ) : (
        <div className="mail-source-surface">
          <div className="flex items-center justify-between gap-3">
            <p className="mail-source-hint">{t(mode === 'markdown' ? 'composer:sourceMode.markdownHint' : 'composer:sourceMode.htmlHint')}</p>
            <Button type="button" variant="outline" size="xs" className="shrink-0" onClick={() => switchMode('visual')}>
              {t('composer:sourceMode.backToVisual')}
            </Button>
          </div>
          <textarea
            ref={sourceRef}
            value={source}
            spellCheck={false}
            aria-label={t('composer:field.body')}
            placeholder={t('composer:sourceMode.placeholder', { mode: mode.toUpperCase() })}
            onChange={(event) => {
              const next = event.target.value
              setSource(next)
              onChange(sourceToHtml(next, mode))
            }}
          />
        </div>
      )}
      <VariablePopover
        active={readOnly ? null : activeVariable}
        mode="draft"
        onClose={() => { setActiveVariable(null); if (editor && !editor.isDestroyed) editor.view.focus() }}
        onFallback={() => undefined}
        onFill={(pos, text) => { editor?.commands.fillTemplateVariable(pos, text) }}
      />
      {ai && (
        <FailureBoundary area="assistant" resetKey={ai.draftId} onFailure={reportFailureTo(ai.client)}>
          <ComposeAi {...ai} editor={editor} readOnly={readOnly} toolbarSlot={aiSlot} />
        </FailureBoundary>
      )}
      {quoteWidget && createPortal(
        <IconButton label={t('composer:editor.showQuote')} size="icon-xs" className="mail-quote-fold-button"
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => { if (editor && !editor.isDestroyed) { expandReplyQuote(editor.view); editor.view.focus() } }}>
          <HugeiconsIcon icon={MoreHorizontalIcon} strokeWidth={2} className="size-3.5" aria-hidden="true" />
        </IconButton>,
        quoteWidget,
      )}
    </div>
  )
}
