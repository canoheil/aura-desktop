import { mount } from 'svelte';
import SettingsApp from './SettingsApp.svelte';
import '@fontsource-variable/vazirmatn';
import './settings.css';

const target = document.getElementById('app');
if (!target) throw new Error('#app missing from settings.html');

export default mount(SettingsApp, { target });
