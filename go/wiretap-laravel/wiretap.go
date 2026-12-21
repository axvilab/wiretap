// Package wiretap sends what a Laravel Go application does to Wiretap
// (https://github.com/axvilab/wiretap), a server of your own that shows it: requests with their
// queries, jobs, commands, scheduled tasks, cache calls, outgoing HTTP calls, mail, logs and
// errors.
//
// Add the package, its query listener and its HTTP client hook to the application's options in
// bootstrap/app.go, and set WIRETAP_ENABLED=true:
//
//	laravel.Options{
//		Packages:      []laravel.Package{wiretap.New()},
//		QueryListener: wiretap.Queries,
//		HTTP:          wiretap.HTTP,
//	}
//
// Everything is recorded from the framework's own hooks and sent in batches from a goroutine of
// its own, so a request never waits for Wiretap. [Dump] sends any value to Wiretap without
// printing it.
package wiretap

import (
	"context"
	"os"
	"sync"
	"sync/atomic"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/web"
)

// flushTimeout is how long the end of a command waits for what is left to be sent.
const flushTimeout = 2 * time.Second

// active is the recorder of the running application, or nil when Wiretap is off. The query
// listener, the HTTP client hook and [Dump] find it here, as the application's options hold
// plain functions.
var active atomic.Pointer[recorder]

// Package connects a Laravel Go application to Wiretap. Create it with [New], or as a value
// when it needs settings of its own:
//
//	&wiretap.Package{IgnorePaths: []string{"health/*"}}
//
// It reads WIRETAP_* variables and does nothing unless WIRETAP_ENABLED is true.
type Package struct {
	// IgnorePaths lists request paths that are not recorded, without the leading /; * stands
	// for anything.
	IgnorePaths []string
	// IgnoreCommands lists console commands that are not recorded, besides the defaults
	// (queue:work, schedule:run, route:*, ...); * stands for anything.
	IgnoreCommands []string

	once     sync.Once
	recorder *recorder
}

// New returns the package to list in the application's Packages.
func New() *Package {
	return &Package{}
}

// Register adds Wiretap's middleware, log handler, error hooks and listeners when
// WIRETAP_ENABLED is true. Laravel may call it more than once; the sender starts once.
func (p *Package) Register(app *laravel.Registrar) error {
	s := settingsFrom(app.Env())
	if !s.enabled {
		return nil
	}
	p.once.Do(func() {
		s.ignorePaths = append(s.ignorePaths, p.IgnorePaths...)
		s.ignoreCommands = append(s.ignoreCommands, p.IgnoreCommands...)
		p.recorder = newRecorder(s, app.Config().App.Name)
		active.Store(p.recorder)
	})
	r := p.recorder

	app.Middleware(func(m *laravel.Middleware) {
		m.Global.Prepend(requestMiddleware{r})
	})
	app.LogHandler(r.logHandler)
	app.Errors(web.Errors{Report: r.reportError, Respond: r.respond})
	app.Listeners(
		laravel.Listen(r.jobProcessed),
		laravel.Listen(r.taskStarting),
		laravel.Listen(r.taskFinished),
	)

	return nil
}

// recorder is what the hooks share: the settings, the open frames and the sender.
type recorder struct {
	settings settings
	redactor redactor
	buffer   *buffer
	sender   *sender
	// workDir makes the places of queries, errors and dumps relative to the application.
	workDir string
	// listening is set once the application's query listener has run, so the framework's
	// query log lines aren't recorded twice.
	listening atomic.Bool

	mu sync.Mutex
	// open holds the frames of jobs, scheduled tasks and commands, which the framework gives
	// no context value of their own, by what their context's log entries name them.
	open map[string]*frame
}

func newRecorder(s settings, service string) *recorder {
	b := newBuffer(s.bufferSize)
	r := &recorder{
		settings: s,
		redactor: newRedactor(s.maskFields),
		buffer:   b,
		sender:   newSender(b, &s, service),
		open:     map[string]*frame{},
	}
	r.workDir, _ = os.Getwd()
	go r.sender.run()

	return r
}

// push sends a frame once it ends.
func (r *recorder) push(f *frame) {
	if done := f.finish(&r.settings, r.redactor); done != nil {
		r.buffer.push(done)
	}
}

// keep records a span in the frame ctx belongs to, if any.
func (r *recorder) keep(ctx context.Context, span recorded) {
	if f := r.frameOf(ctx); f != nil {
		f.record(span, r.settings.maxEvents)
	}
}

type frameKey struct{}

// frameOf returns the frame of the request, job, scheduled task or command that ctx runs for,
// or nil when ctx belongs to none, such as a worker's own polling.
func (r *recorder) frameOf(ctx context.Context) *frame {
	if f, ok := ctx.Value(frameKey{}).(*frame); ok {
		return f
	}
	work := workOf(ctx)
	switch {
	case work.task != "":
		return r.opened(kindSchedule+":"+work.task, nil)
	case work.jobID != "" && (work.command == "" || r.ignoredCommand(work.command)):
		return r.opened(kindJob+":"+work.jobID, func() *frame {
			f := newFrame(kindJob, work.job)
			continueJob(ctx, f)
			return f
		})
	case work.command != "" && !r.ignoredCommand(work.command):
		return r.opened(kindCommand+":"+work.command, func() *frame {
			return newFrame(kindCommand, work.command)
		})
	}

	return nil
}

// opened returns the open frame under key, opening it with open when there is none and open
// isn't nil.
func (r *recorder) opened(key string, open func() *frame) *frame {
	r.mu.Lock()
	defer r.mu.Unlock()
	if f, ok := r.open[key]; ok {
		return f
	}
	if open == nil {
		return nil
	}
	if len(r.open) >= maxOpen {
		r.forgetStale()
	}
	f := open()
	r.open[key] = f

	return f
}

// maxOpen is how many frames may be open before those that never ended are forgotten, such as
// a job run inside another job, which ends without an event of its own.
const maxOpen = 1000

// forgetStale drops open frames older than an hour.
func (r *recorder) forgetStale() {
	for key, f := range r.open {
		f.mu.Lock()
		stale := time.Since(f.started) > time.Hour
		f.mu.Unlock()
		if stale {
			delete(r.open, key)
		}
	}
}

// close removes the open frame under key and returns it, or opens a new one with open.
func (r *recorder) close(key string, open func() *frame) *frame {
	r.mu.Lock()
	defer r.mu.Unlock()
	if f, ok := r.open[key]; ok {
		delete(r.open, key)
		return f
	}

	return open()
}

func (r *recorder) ignoredCommand(name string) bool {
	return matchesAny(r.settings.ignoreCommands, name)
}
