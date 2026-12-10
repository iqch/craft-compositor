'use strict';
(() => {
	const app = document.getElementById('app');
	const endpoint = app.dataset.endpoint;
	const byId = id => document.getElementById(id);
	const frameSlider = byId('frame-slider');
	const frameInput = byId('frame-number');
	const preview = byId('preview-image');
	const placeholder = byId('preview-placeholder');
	const status = byId('status');
	let frame = Number(app.dataset.frame);
	let minFrame = frame;
	let maxFrame = frame;
	let currentRequest = false;
	let requestedFrame = null;
	let reloadQueued = false;
	let activeOutput = 0;
	let renderSerial = 0;
	let outputs = [];
	let stats = null;

	function setStatus(message, kind = '') {
		status.textContent = message;
		status.parentElement.className = `top-status ${kind}`.trim();
		byId('footer-state').textContent = message;
	}
	function formatMilliseconds(ms) {
		return Number(ms || 0).toLocaleString('en-US', {maximumFractionDigits: 2});
	}
	function setFrame(value) {
		frame = Math.min(maxFrame, Math.max(minFrame, Math.round(Number(value) || minFrame)));
		frameInput.value = String(frame);
		frameSlider.value = String(frame);
		const denominator = maxFrame - minFrame || 1;
		frameSlider.style.setProperty('--position', `${100 * (frame - minFrame) / denominator}%`);
		queueRender();
	}
	function renderTicks() {
		const ticks = byId('timeline-ticks');
		ticks.replaceChildren();
		const count = Math.min(10, Math.max(1, maxFrame - minFrame));
		for (let index = 0; index <= count; index += 1) {
			const tick = document.createElement('span');
			tick.textContent = String(Math.round(minFrame + index * (maxFrame - minFrame) / count));
			ticks.append(tick);
		}
	}
	function clearRender(message) {
		preview.hidden = true;
		preview.removeAttribute('src');
		placeholder.hidden = false;
		placeholder.textContent = message;
		byId('render-summary').textContent = message;
	}
	function displayOutput(index) {
		activeOutput = index;
		const item = outputs[index];
		const tabs = byId('result-tabs');
		for (const [i, tab] of [...tabs.children].entries()) {
			tab.setAttribute('aria-selected', String(i === index));
			tab.tabIndex = i === index ? 0 : -1;
		}
		const details = byId('result-details');
		details.replaceChildren();
		if (!item) {
			clearRender('No rendered outputs');
			return;
		}
		const file = document.createElement('span');
		file.className = 'result-file';
		file.textContent = item.storage === 'memory' ? `Memory · ${item.filename || 'render'}` : (item.file || 'No file path');
		const bands = document.createElement('span');
		bands.className = 'result-badge';
		bands.textContent = `${item.bands ?? '—'} bands`;
		details.append(file, bands);
		if (item.download_url) {
			const download = document.createElement('a');
			download.href = item.download_url;
			download.textContent = `Download ${item.filename || 'render'}`;
			download.className = 'result-download';
			details.append(download);
		}
		byId('preview-label').textContent = item.node || `Output ${index + 1}`;
		if (item.preview_url) {
			preview.onload = () => {
				byId('preview-resolution').textContent = `${preview.naturalWidth} × ${preview.naturalHeight}`;
			};
			preview.onerror = () => clearRender('Preview image could not be loaded');
			preview.src = `${item.preview_url}?v=${renderSerial}`;
			preview.hidden = false;
			placeholder.hidden = true;
		} else {
			clearRender(item.download_url ? 'Memory output ready · download to view this format' : 'No preview for this output');
			byId('preview-resolution').textContent = '—';
		}
	}
	function showResults() {
		const tabs = byId('result-tabs');
		tabs.replaceChildren();
		byId('result-count').textContent = `${outputs.length} output${outputs.length === 1 ? '' : 's'}`;
		for (const [index, item] of outputs.entries()) {
			const tab = document.createElement('button');
			tab.type = 'button';
			tab.setAttribute('role', 'tab');
			tab.setAttribute('aria-label', `${item.node || 'Output'} ${index + 1}`);
			tab.textContent = item.node || `Output ${index + 1}`;
			tab.addEventListener('click', () => displayOutput(index));
			tabs.append(tab);
		}
		displayOutput(Math.min(activeOutput, Math.max(0, outputs.length - 1)));
	}
	function makeMetric(label, value) {
		const container = document.createElement('div');
		container.className = 'metric';
		const amount = document.createElement('div');
		amount.className = 'metric-value';
		amount.textContent = String(value);
		const caption = document.createElement('div');
		caption.className = 'metric-label';
		caption.textContent = label;
		container.append(amount, caption);
		return container;
	}
	function showStatistics(report) {
		stats = report;
		byId('stats-frame').textContent = `Frame ${report.frame}`;
		const nodes = Array.isArray(report.nodes) ? report.nodes : [];
		const executions = nodes.reduce((sum, node) => sum + (node.executions || 0), 0);
		const hits = nodes.reduce((sum, node) => sum + (node.cache_hits || 0), 0);
		const summary = byId('stats-summary');
		summary.replaceChildren(makeMetric('Render time, ms', formatMilliseconds(report.elapsed_ms)), makeMetric('Node executions', executions), makeMetric('Cache hits', hits), makeMetric('Nodes', nodes.length));
		const table = byId('stats-rows');
		table.replaceChildren();
		for (const node of [...nodes].sort((a, b) => (b.inclusive_ms || 0) - (a.inclusive_ms || 0))) {
			const row = document.createElement('tr');
			const name = document.createElement('td');
			name.textContent = node.name || `Node ${node.id}`;
			name.title = name.textContent;
			const exec = document.createElement('td');
			exec.className = 'num hot';
			exec.textContent = String(node.executions || 0);
			const hit = document.createElement('td');
			hit.className = 'num muted';
			hit.textContent = String(node.cache_hits || 0);
			const ms = document.createElement('td');
			ms.className = 'num';
			ms.textContent = formatMilliseconds(node.inclusive_ms);
			row.append(name, exec, hit, ms);
			table.append(row);
		}
		byId('render-summary').textContent = `${formatMilliseconds(report.elapsed_ms)} ms · ${nodes.length} nodes`;
	}
	function readOverrides() {
		const raw = byId('override-json').value.trim();
		const parsed = JSON.parse(raw || '{}');
		if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) throw new Error('Overrides must be a JSON object');
		return parsed;
	}
	async function runRender(selectedFrame) {
		currentRequest = true;
		setStatus(`Rendering frame ${selectedFrame}…`, 'busy');
		let overrides;
		try {
			overrides = readOverrides();
			const response = await fetch(endpoint, {method: 'POST', headers: {'Content-Type':'application/json'}, body: JSON.stringify({frame:selectedFrame, override:overrides}), cache:'no-store'});
			const data = await response.json();
			if (!response.ok) throw new Error(data.error || `HTTP ${response.status}`);
			if (selectedFrame === frame) {
				renderSerial += 1;
				outputs = Array.isArray(data.results) ? data.results : [];
				showStatistics(data.diagnostics || {});
				showResults();
				setStatus(`Frame ${selectedFrame} rendered`);
			} else {
				setStatus(`Frame ${selectedFrame} complete`);
			}
		} catch (error) {
			setStatus(`Render failed: ${error.message}`, 'error');
			clearRender(`Render failed: ${error.message}`);
		} finally {
			currentRequest = false;
			if (reloadQueued) {
				reloadQueued = false;
				reloadScript();
			} else if (requestedFrame !== null) {
				const next = requestedFrame;
				requestedFrame = null;
				if (next !== selectedFrame) runRender(next);
			}
		}
	}
	function queueRender() {
		if (currentRequest) {requestedFrame = frame;return;}
		runRender(frame);
	}
	function applyConfig(config) {
		minFrame = Number(config.first_frame);
		maxFrame = Number(config.last_frame);
		frameSlider.min = String(minFrame);
		frameSlider.max = String(maxFrame);
		frameSlider.step = '1';
		frameInput.min = String(minFrame);
		frameInput.max = String(maxFrame);
		byId('frame-range').textContent = `${minFrame}–${maxFrame} · ${config.frame_rate} fps`;
		renderTicks();
	}
	async function reloadScript() {
		if (currentRequest) {
			reloadQueued = true;
			setStatus('Reload scheduled after current render');
			return;
		}
		currentRequest = true;
		setStatus('Reloading script…', 'busy');
		let success = false;
		try {
			const response = await fetch(`${endpoint}/reload`, {method:'POST', cache:'no-store'});
			const config = await response.json();
			if (!response.ok) throw new Error(config.error || `HTTP ${response.status}`);
			applyConfig(config);
			outputs = [];
			activeOutput = 0;
			stats = null;
			showResults();
			byId('stats-rows').replaceChildren();
			byId('stats-summary').replaceChildren();
			byId('stats-frame').textContent = '—';
			requestedFrame = null;
			frame = Math.min(maxFrame, Math.max(minFrame, frame));
			frameInput.value = String(frame);
			frameSlider.value = String(frame);
			setStatus('Script reloaded');
			success = true;
		} catch (error) {
			setStatus(`Reload failed: ${error.message} (previous script retained)`, 'error');
		} finally {
			currentRequest = false;
			if (success) queueRender();
			else if (requestedFrame !== null) {
				requestedFrame = null;
				queueRender();
			}
		}
	}
	async function start() {
		try {
			const response = await fetch(`${endpoint}/config`, {cache:'no-store'});
			if (!response.ok) throw new Error('Cannot load project settings');
			applyConfig(await response.json());
			setFrame(frame);
		} catch (error) {setStatus(error.message, 'error');}
	}
	frameSlider.addEventListener('change', event => setFrame(event.target.value));
	frameInput.addEventListener('change', event => setFrame(event.target.value));
	byId('prev-frame').addEventListener('click', () => setFrame(frame - 1));
	byId('next-frame').addEventListener('click', () => setFrame(frame + 1));
	byId('render-now').addEventListener('click', () => queueRender());
	byId('reload-script').addEventListener('click', reloadScript);
	start();
})();
