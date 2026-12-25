import test from 'node:test';
import assert from 'node:assert/strict';
import { languages, translate, validateTranslations } from '../desktop-ui/i18n.js';

test('all 18 languages have complete UI and common message tables', () => {
  assert.equal(Object.keys(languages).length, 18);
  assert.deepEqual(validateTranslations(), []);
  for (const language of Object.keys(languages)) {
    assert.ok(translate('Settings', language));
    assert.ok(translate('Time limit exceeded', language));
  }
});

test('unknown technical messages remain readable', () => {
  assert.equal(translate('Unknown engine error', 'de'), 'Unknown engine error');
  assert.match(translate('Time limit exceeded Log: example.log', 'de'), /example\.log$/);
});
