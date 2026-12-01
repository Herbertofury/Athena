import io
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
import zipfile
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'tools'))
import reference_bundle as bundle

class ReferenceBundleTests(unittest.TestCase):
    def changed(self, change):
        original = bundle.build(ROOT)
        stream = io.BytesIO()
        with zipfile.ZipFile(io.BytesIO(original)) as source, zipfile.ZipFile(stream, 'w') as target:
            for entry in source.infolist():
                name, data = change(entry.filename, source.read(entry))
                target.writestr(entry if name == entry.filename else name, data)
        return stream.getvalue()
    def test_repeatable_complete_reference(self):
        first = bundle.build(ROOT)
        self.assertEqual(first, bundle.build(ROOT))
        manifest = bundle.checked_release(ROOT)
        self.assertTrue({
            'PORTFOLIO_PILLARS.md',
            'FIVE_PRODUCT_EXPERIENCE_PILLARS.md',
            'PRODUCT_INVARIANTS.md',
        } <= set(manifest['files']))
        with zipfile.ZipFile(io.BytesIO(first)) as archive:
            self.assertEqual(set(archive.namelist()), set(manifest['files']) | {'REFERENCE-MANIFEST.json'})
        self.assertEqual(bundle.verify(ROOT, first)['documents'], len(manifest['files']))
    def test_action_independence_is_routed_in_the_packaged_release(self):
        with zipfile.ZipFile(io.BytesIO(bundle.build(ROOT))) as archive:
            rules = archive.read('PRODUCT_INVARIANTS.md').decode('utf-8')
            index = archive.read('PORTFOLIO_PILLARS.md').decode('utf-8')
            perf = archive.read('PERFORMANCE_ACCEPTANCE.md').decode('utf-8')
            help_text = archive.read('FIVE_PRODUCT_EXPERIENCE_PILLARS.md').decode('utf-8')
        self.assertIn(20, bundle.checked_release(ROOT)['invariantIds'])
        self.assertIn('20. Independent actions and responsive controls', rules)
        self.assertIn('PRODUCT_INVARIANTS.md#20-independent-actions-and-responsive-controls', index)
        self.assertIn('## Concurrent interaction proof', perf)
        self.assertIn('**Scoped updates are the default.**', rules)
        self.assertIn('**Additions must pay their way.**', rules)
        self.assertIn('New features and new pillars', index)
        self.assertIn('FIVE_PRODUCT_EXPERIENCE_PILLARS.md#detailed-help-for-every-actionable-control', index)
        self.assertIn('### Detailed help for every actionable control', help_text)
        self.assertIn('without activating the original action', help_text)
        self.assertIn('FIVE_PRODUCT_EXPERIENCE_PILLARS.md#customizability-by-default', index)
        self.assertIn('### Customizability by default', help_text)
        self.assertIn('turn almost every UI element or feature on or off', help_text)
        self.assertIn('Hide is not disable', help_text)
        self.assertIn('### Moddability by design', help_text)
        self.assertIn('semantic design tokens', help_text)
        self.assertIn('without editing or rebuilding application source', help_text)
        self.assertIn('a model, example, or preset is not proof', help_text)
        self.assertIn('FIVE_PRODUCT_EXPERIENCE_PILLARS.md#moddability-by-design', index)
        self.assertIn('FIVE_PRODUCT_EXPERIENCE_PILLARS.md#operation-status-at-a-glance', index)
        self.assertIn('### Operation status at a glance', help_text)
        self.assertIn('compact, docked bottom status strip', help_text)
        self.assertIn('activity-only floating mode', help_text)
        self.assertIn('not idle, healthy, or finished', help_text)
        self.assertIn('Proof in the existing Instant Access check', help_text)
        self.assertIn('PRODUCT_INVARIANTS.md#fix-obvious-defects-without-waiting', index)
        self.assertIn('### Fix obvious defects without waiting', rules)
        self.assertIn('prepare and test a reversible dev-only fix first', rules)
        self.assertIn('document exactly how to restore it in the relevant dev files', rules)
        self.assertIn('PRODUCT_INVARIANTS.md#treat-each-requirement-as-critical', index)
        self.assertIn('### Treat each requirement as critical', rules)
        self.assertIn('a small substitute for the requested result is not', rules)
        self.assertIn('stop when the requested outcome is demonstrated', rules)
        self.assertIn('PRODUCT_INVARIANTS.md#resolve-actionable-errors-before-closeout', index)
        self.assertIn('### Resolve actionable errors before closeout', rules)
        self.assertIn('rerun the same failing scenario', rules)
        self.assertIn('Do not hide, mute, filter, or downgrade messages', rules)
        self.assertIn('PRODUCT_INVARIANTS.md#exhaust-authorized-recovery-before-escalating', index)
        self.assertIn('### Exhaust authorized recovery before escalating', rules)
        self.assertIn('read back uncertain writes before repeating them', rules)
        self.assertIn('Do not treat that handoff as a completed closeout', rules)

        self.assertIn('PERFORMANCE_ACCEPTANCE.md#scoped-updates-for-any-state-change', index)
        self.assertIn('### Scoped updates for any state change', perf)
        self.assertIn('PERFORMANCE_ACCEPTANCE.md#incremental-refresh-after-installation', index)
        self.assertIn('### Incremental refresh after installation', perf)

    def test_tamper_not_accepted_even_with_self_consistent_archive(self):
        data = self.changed(lambda name, data: (name, data.replace(b'Athena', b'athena')))
        with self.assertRaises(ValueError): bundle.verify(ROOT, data)
    def test_traversal_not_extracted_or_accepted(self):
        data = self.changed(lambda name, data: ('../outside.md', data) if name == 'RUNTIME_PROOF.md' else (name, data))
        with self.assertRaises(ValueError): bundle.verify(ROOT, data)
    def test_extra_entries_rejected(self):
        stream = io.BytesIO(bundle.build(ROOT))
        with zipfile.ZipFile(stream, 'a') as archive: archive.writestr('extra.txt', b'not canonical')
        with self.assertRaises(ValueError): bundle.verify(ROOT, stream.getvalue())
    def test_duplicate_member_rejected(self):
        import warnings
        stream = io.BytesIO(bundle.build(ROOT))
        with warnings.catch_warnings():
            warnings.simplefilter('ignore', UserWarning)
            with zipfile.ZipFile(stream, 'a') as archive: archive.writestr('RUNTIME_PROOF.md', b'duplicate')
        with self.assertRaises(ValueError): bundle.verify(ROOT, stream.getvalue())
    def test_canonical_source_drift_rejected(self):
        import shutil
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp)/'guidance'
            shutil.copytree(ROOT, source)
            (source/'RUNTIME_PROOF.md').write_text('changed')
            with self.assertRaises(ValueError): bundle.build(source)
    def test_oversized_input_rejected(self):
        with self.assertRaises(ValueError): bundle.verify(ROOT, b'0' * (bundle.LIMIT + 1))
    def test_cli_preserves_existing_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp)/'reference.zip'
            command = [sys.executable, str(ROOT/'tools/reference_bundle.py'), '--output', str(output)]
            self.assertEqual(subprocess.run(command, capture_output=True).returncode, 0)
            first = output.read_bytes()
            self.assertEqual(subprocess.run(command, capture_output=True).returncode, 2)
            self.assertEqual(output.read_bytes(), first)
            self.assertEqual(subprocess.run([*command[:-2], '--verify', str(output)], capture_output=True).returncode, 0)
if __name__ == '__main__': unittest.main()
