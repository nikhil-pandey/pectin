//! Job boundaries, hazards, copy ordering and failure recovery. Keep each
//! assertion beside the operation that first makes a submission visible.
use super::{
    H, Image, Mode, Ordering, TICKET, W, Work, finish, pending, queue, submit_before, wait_resource,
};

const ORIGIN: [f32; 2] = [0.; 2];

impl Work<'_> {
    pub(super) fn cases(&mut self) {
        let a = self.image(c"A", W, H);
        let b = self.image(c"B", W, H);
        let scan = self.image(c"scanout", W, H);
        self.join_and_wait(&a, &b);
        let mut small = self.image(c"small", 64, 64);
        let other = self.image(c"small 2", 64, 64);
        self.side_jobs(&a, &mut small, &other);
        self.repeated_pictures(&a, &other);
        self.pressure(&a, &small, &other);
        self.pass_order(&a);
        self.display_copy(&a, &b, &scan);
        self.shadow_copy(&a);

        queue::refuse_next();
        a.rect();
        self.pass(&a);
        self.renderer.flush();
        assert!(!finish());
        self.settled();
        TICKET.failed.store(0, Ordering::Relaxed);
        a.rect();
        self.pass(&a);
        self.renderer.flush();
        assert!(finish());
        self.advance(1);
    }

    fn join_and_wait(&mut self, a: &Image, b: &Image) {
        a.rect();
        self.pass(a);
        self.pass(a);
        a.rect();
        assert_eq!(queue::count(), self.at);
        assert_eq!(pending(), 2);
        assert_eq!(TICKET.outstanding.load(Ordering::Relaxed), 2);
        self.renderer.flush();
        assert!(finish());
        self.advance(1);
        let job = queue::stats(self.at - 1);
        assert_eq!((job.draws, job.called, job.loads, job.stores), (4, 6, 1, 1));
        assert_eq!(job.store_addr[0], a.va());
        assert!((2..100).contains(&job.supertiles));

        // Waiting for a pass on its own sends the job off.
        self.pass(a);
        assert_eq!(queue::count(), self.at);
        assert!(finish());
        self.advance(1);
        let job = queue::stats(self.at - 1);
        assert_eq!((job.draws, job.called), (1, 1));
        self.pass(a);
        wait_resource(a);
        self.advance(1);

        a.rect();
        self.pass(a);
        self.pass(b);
        assert_eq!(queue::count(), self.at + 1);
        a.rect();
        assert_eq!(queue::count(), self.at + 2);
        self.renderer.flush();
        assert!(finish());
        self.advance(3);
        let first = queue::stats(self.at - 3);
        assert_eq!((first.store_addr[0], first.draws), (a.va(), 2));
        assert_eq!(queue::stats(self.at - 2).store_addr[0], b.va());
        assert_eq!(queue::stats(self.at - 1).store_addr[0], a.va());
    }

    fn side_jobs(&mut self, a: &Image, small: &mut Image, other: &Image) {
        // Independent small jobs can precede the open desktop job.
        a.rect();
        small.rect();
        other.picture(small, ORIGIN);
        a.picture(other, ORIGIN);
        small.rect();
        assert_eq!(queue::count(), self.at + 2);
        a.rect();
        self.renderer.flush();
        self.expect(small, 1);
        self.expect(other, 1);
        self.expect(small, 1);
        self.expect(a, 3);
        self.settled();

        a.picture(small, ORIGIN);
        small.rect();
        a.picture(small, ORIGIN);
        other.picture(a, ORIGIN);
        a.rect();
        self.renderer.flush();
        self.expect(a, 1);
        self.expect(small, 1);
        self.expect(a, 1);
        self.expect(other, 1);
        self.expect(a, 1);
        self.settled();

        // The open pass has touched only the 50x50 scissor at (600, 300).
        a.rect();
        self.pass(a);
        other.picture(a, [900., 500.]);
        small.picture(a, [900., 500.]);
        small.picture(a, [550., 280.]);
        a.rect();
        self.renderer.flush();
        assert!(finish());
        self.expect(other, 1);
        self.expect(small, 1);
        self.expect(a, 2);
        self.expect(small, 1);
        self.expect(a, 1);
        self.settled();

        a.rect();
        small.rect();
        other.picture(a, ORIGIN);
        a.rect();
        self.renderer.flush();
        self.expect(small, 1);
        self.expect(a, 1);
        self.expect(other, 1);
        self.expect(a, 1);
        self.settled();

        // Two handles for a single IOSurface.
        let mut alias = self.image(c"alias", 64, 64);
        alias.set_surface_id(7);
        small.set_surface_id(7);
        a.picture(small, ORIGIN);
        alias.rect();
        a.rect();
        self.renderer.flush();
        self.expect(a, 1);
        self.expect(&alias, 1);
        self.expect(a, 1);
        self.settled();
        small.set_surface_id(0);

        a.rect();
        small.clear();
        small.rect();
        a.rect();
        a.clear();
        a.rect();
        self.renderer.flush();
        self.expect(small, 1);
        self.expect(a, 2);
        self.expect(a, 1);
        self.settled();

        // Leave the large target open until an actual dependency.
        a.rect();
        submit_before(small, other);
        assert_eq!(queue::count(), self.at);
        self.begin(small, Mode::Side).end();
        self.expect(small, 1);
        self.pass(a);
        a.picture(small, ORIGIN);
        assert_eq!(queue::count(), self.at);
        submit_before(small, other);
        self.expect(a, 3);
        a.rect();
        submit_before(small, other);
        assert_eq!(queue::count(), self.at);
        submit_before(small, a);
        self.expect(a, 1);
        assert!(finish());
        self.renderer.flush();
        self.settled();
    }

    fn repeated_pictures(&mut self, a: &Image, other: &Image) {
        let mut generation = 100;
        let mut texels = [0x5555_5555; 256];
        let mut label = self.image(c"label", 90, 28);
        let mut u = 0.;
        for i in 0..9 {
            match i {
                3 => texels[40] ^= 1,
                5 => generation += 1,
                7 => u = 1.,
                _ => {}
            }
            label.set_generation(generation);
            label.clear();
            generation += 1;
            label.wrote(generation);
            label.set_generation(generation);
            if i & 1 != 0 {
                other.rect();
            }
            label.text(&texels, u);
            generation += 1;
            label.wrote(generation);
            a.picture(&label, [u, 0.]);
            self.renderer.flush();
            if i & 1 != 0 {
                self.expect(other, 1);
            }
            if matches!(i, 0 | 3 | 5 | 7) {
                self.expect(&label, 1);
            }
            self.expect(a, 1);
            self.settled();
        }
        label.clear();
        label.text(&texels, 0.);
        self.renderer.flush();
        self.expect(&label, 1);
    }

    fn pressure(&mut self, a: &Image, small: &Image, other: &Image) {
        a.rect();
        for i in 0..60 {
            if i & 1 != 0 { small } else { other }.rect();
        }
        a.rect();
        self.renderer.flush();
        for i in 0..60 {
            self.expect(if i & 1 != 0 { small } else { other }, 1);
        }
        self.expect(a, 2);
        self.settled();

        // A failure on the side must reach the large job's passes.
        a.rect();
        self.pass(a);
        queue::refuse_next();
        small.rect();
        self.renderer.flush();
        assert!(!finish());
        TICKET.failed.store(0, Ordering::Relaxed);
        self.at = queue::count();
        self.settled();
    }

    fn pass_order(&mut self, a: &Image) {
        a.rect();
        self.begin(a, Mode::Separate).end();
        a.rect();
        self.renderer.flush();
        assert!(finish());
        self.advance(3);
        let job = queue::stats(self.at - 2);
        assert_eq!((job.called, job.draws), (0, 1));

        // A memory writer must follow the open job.
        a.rect();
        let pass = self.begin(a, Mode::Share);
        pass.writes_memory();
        pass.end();
        assert_eq!(queue::count(), self.at + 2);
        assert_eq!(queue::stats(self.at).draws, 1);
        assert_eq!(queue::stats(self.at + 1).called, 0);
        assert!(finish());
        self.advance(2);

        a.rect();
        let pass = self.begin(a, Mode::Share);
        self.renderer.flush();
        pass.end();
        a.rect();
        self.renderer.flush();
        assert!(finish());
        self.advance(2);
        assert_eq!(queue::stats(self.at - 2).draws, 1);
        let job = queue::stats(self.at - 1);
        assert_eq!((job.draws, job.called), (2, 1));

        // More passes than a single job or the pass pools can hold.
        for _ in 0..40 {
            self.pass(a);
        }
        self.renderer.flush();
        assert!(finish());
        let first = self.at;
        self.at = queue::count();
        let draws: u32 = (first..self.at).map(|i| queue::stats(i).draws).sum();
        self.settled();
        assert_eq!(draws, 40);
        assert!((4..20).contains(&(self.at - first)));
    }

    fn display_copy(&mut self, a: &Image, b: &Image, scan: &Image) {
        a.pair(scan);
        a.rect();
        self.pass(a);
        a.present(scan, [600, 300, 650, 350]);
        self.pass(a);
        self.renderer.flush();
        assert!(finish());
        self.advance(2);
        let job = queue::stats(self.at - 2);
        assert_eq!((job.stores, job.store_addr[1]), (2, scan.va()));
        assert_eq!(queue::stats(self.at - 1).stores, 1);
        scan.forget();

        let mut sequence = 0;
        a.rect();
        assert_eq!(scan.draw_alone(b, &mut sequence), -1); // MFWS_OPEN
        assert_eq!(sequence, 0);
        assert_eq!(queue::count(), self.at);
        a.rect();
        self.renderer.flush();
        self.expect(a, 2);
        self.settled();
        assert_eq!(scan.draw_alone(b, &mut sequence), 1);
        assert_eq!(sequence, queue::last());
        assert_eq!(queue::count(), self.at + 1);
        self.expect(scan, 1);
        self.renderer.wait(sequence);
        a.rect();
        self.renderer.flush();
        self.expect(a, 1);
        self.settled();
    }
}
