use super::*;

impl Daymark{
    pub fn next_attempt(&self,id:Uuid)->Option<Instant<Tz>>{
        if !self.options.sync||self.paused.is_some(){return None}
        self.next.get(&id).filter(|t|**t!=Instant::<Utc>::MAX_UTC&&**t>Utc::now()).map(|d|d.with_timezone(&self.display))
    }
    pub fn account(&self,id:Uuid)->Option<&Arc<Account>>{self.accounts.iter().find(|a|a.id==id)}
    pub(super) fn launch(&mut self,ctx:&ComponentContext<Self>,action:Action,interactive:bool){
        if self.job.is_some(){return}
        if !interactive&&!self.profile.demo{
            self.paused=platform::refresh::pause_reason(self.options.metered);
            if self.paused.is_some(){self.queue.clear();return}
        }
        if self.profile.demo&&action.id().is_none()&&self.accounts.iter().any(|a|a.provider==action.provider()){
            self.info("This sample account is already connected. Choose Sync now to refresh it.");return
        }
        if let Some(id)=action.id()
            && matches!(self.issues.get(&id),Some(Problem::Busy(_))) && self.next.get(&id).is_some_and(|d|*d>Utc::now()){
            self.error(format!("The provider requested a pause. Retry after {}.",self.next[&id].with_timezone(&self.display).format("%b %-d, %H:%M")));
            return
        }
        let tag=Uuid::new_v4();
        let cancel=Arc::new(AtomicBool::new(false));
        let stop=Arc::clone(&cancel);
        let text=if self.profile.demo{format!("Loading {} sample…",action.provider().name())}else{match action{Action::Connect(_)|Action::SignIn(..)|Action::Reconnect(_)=>format!("Complete {} sign-in in your browser…",action.provider().name()),_=>format!("Contacting {}…",action.provider().name())}};
        self.job=Some(Job{tag,cancel,text,interactive});
        let profile=self.profile.clone();
        let completion=ctx.completion();
        let _task=ctx.spawn_background(move|_|{
            let id=action.id();
            let result=accounts::run(&profile,action,stop,move |progress|{
                let _=completion.clone().complete(Message::Progress(tag,progress));
            });
            Message::SyncResult(tag,id,result.map(Arc::new))
        });
    }
    pub(super) fn schedule(&mut self,ctx:&ComponentContext<Self>,manual:bool){
        if (self.profile.demo&&!manual)||self.job.is_some() || !self.queue.is_empty(){return}
        if !manual&&self.accounts.is_empty(){self.paused=None;return}
        if self.paused.is_some()&&!manual{
            self.paused=platform::refresh::pause_reason(self.options.metered);
            if self.paused.is_some(){return}
        }
        let now=Utc::now();
        for a in &self.accounts{
            let retry=self.next.get(&a.id).copied().unwrap_or(a.refreshed+Span::minutes(accounts::INTERVAL));
            if !manual && (a.selected.is_empty() || retry>now) { continue }
            if manual && retry>now && matches!(self.issues.get(&a.id),Some(Problem::Busy(_))){continue}
            self.queue.push_back(Action::Refresh(a.clone(),a.selected.clone()));
        }
        if let Some(action)=self.queue.pop_front(){self.launch(ctx,action,manual)}
        else if manual{self.info("No connections are ready to refresh.")}
    }
    fn finish(&mut self,ctx:&ComponentContext<Self>,tag:Uuid,id:Option<Uuid>,result:Result<Arc<Outcome>,Problem>){
        if self.job.as_ref().is_none_or(|job|job.tag!=tag){return}
        let manual=self.job.take().is_some_and(|job|job.interactive);
        match result {
            Ok(done)=>match &*done{
                Outcome::Synced(account)=>{
                    let id=account.id;
                    self.next.remove(&id);self.issues.remove(&id);self.pending_sources.remove(&id);
                    if let Some(previous)=self.accounts.iter_mut().find(|c|c.id==id){*previous=account.clone();}
                    else{self.accounts.push(account.clone());}
                    if self.page==Page::Details&&let Some(selected)=&self.current&&selected.calendar_id.starts_with("remote-"){
                        let changed=self.accounts.iter().flat_map(|a|a.events.iter()).find(|e|e.id==selected.id).cloned();
                        if changed.is_none(){self.navigate(Page::Calendar);self.info("That appointment is no longer on a connected calendar.");}
                        self.current=changed;
                    }
                    let saved=self.transfer.consume(&self.profile,account);
                    self.reload();
                    self.check_reminders();
                    if manual {
                        if matches!(self.page,Page::Setup(_)|Page::Accounts)||self.page==Page::Choose(id){self.page=Page::Accounts}
                        let events=account.events.len();let calendars=account.selected.len();
                        self.info(format!("{} updated. {events} appointment{} across {calendars} calendar{}.",account.label,
                            if events==1{""}else{"s"},if calendars==1{""}else{"s"}));
                    }
                    if saved.is_err(){self.error("Sync finished, but the imported sign-in suggestion couldn’t be removed.")}
                }
                Outcome::Catalog(id,sources)|Outcome::Review(id,sources)=>{
                    let missing=matches!(&*done,Outcome::Review(..));
                    if missing{
                        self.issues.insert(*id,Problem::Selection);
                        self.next.insert(*id,Instant::<Utc>::MAX_UTC);
                        self.pending_sources.insert(*id,sources.clone());
                    }
                    if self.page==Page::Choose(*id)||(missing&&manual&&self.page==Page::Accounts){
                        if self.page!=Page::Choose(*id){self.choose_calendars(*id);}
                        self.selected.retain(|s|sources.iter().any(|c|c.id==*s));
                        self.sources=sources.clone();
                        self.info(if missing{"A calendar is no longer available. Review your selection before applying any changes."}
                            else{"Calendar list updated. Choose which calendars to keep on this PC."});
                    }else if missing&&manual{self.error(Problem::Selection.message());}
                }
            },
            Err(problem)=>{
                if let Some(id)=id&&!matches!(problem,Problem::Declined){
                    self.next.insert(id,accounts::retry_after(Utc::now(),&problem));
                    if problem!=Problem::Cancelled{self.issues.insert(id,problem.clone());}
                }
                if manual{self.error(problem.message())}
            }
        }
        if let Some(action)=self.queue.pop_front(){self.launch(ctx,action,manual);}
    }
    fn choose_calendars(&mut self,id:Uuid){
        if let Some(a)=self.account(id).cloned(){
            self.sources=self.pending_sources.get(&id).unwrap_or(&a.sources).clone();
            self.selected=a.selected.iter().filter(|s|self.sources.iter().any(|c|&c.id==*s)).cloned().collect();
            self.navigate(Page::Choose(id));
        }
    }
    pub(super) fn connection(&mut self,msg:Message,ctx:&ComponentContext<Self>)->Check<()>{
        use Message::*;
        match msg{
            Metered(value)=>{
                self.options.metered=value;self.preferences()?;
                if self.options.sync{self.schedule(ctx,false);}
            }
            Automatic(value)=>{
                self.options.sync=value;
                self.preferences()?;
                if value{self.schedule(ctx,false);}else{
                    self.paused=None;self.queue.clear();
                    if let Some(job)=&self.job&&!job.interactive{job.cancel.store(true,Ordering::Release);}
                }
            }
            Client(s)=>self.client=s,
            Configure(provider)=>{
                if self.job.is_some(){return Err("Finish the active request first.")}
                let app=Registration{client_id:self.client.trim().into(),client_secret:String::new()};
                accounts::configure(&self.profile,provider,&app).map_err(|_|"Check the Microsoft desktop application ID. Use a GUID without braces.")?;
                self.client.clear();self.info("Registration saved. Connect to sign in with Microsoft.");
            }
            Meeting(id,kind)=>{
                if self.profile.demo{return Err("Sample links are for preview only.")}
                let links=self.accounts.iter().find_map(|a|a.links.get(&id)).ok_or("The meeting link is no longer available.")?;
                platform::meeting(links,kind).map_err(|_|"Couldn’t open this event link in your browser.")?
            }
            OpenLink(url)=>platform::browser(url).map_err(|_|"Couldn’t open the default browser.")?,
            Connect(p)=>{
                let hint=if self.page==crate::app::Page::Setup(p){self.transfer.hint(p).unwrap_or_default().to_owned()}else{String::new()};
                self.launch(ctx,if self.profile.demo{Action::Connect(p)}else{Action::SignIn(p,hint,self.accounts.clone())},true)
            }
            Reconnect(id)=>if let Some(a)=self.account(id){self.launch(ctx,Action::Reconnect(a.clone()),true)},
            RefreshAll=>self.schedule(ctx,true),
            Refresh(id)=>if let Some(a)=self.account(id){self.launch(ctx,Action::Refresh(a.clone(),a.selected.clone()),true)},
            Discover(id)=>if let Some(a)=self.account(id){self.launch(ctx,Action::Discover(a.clone()),true)},
            Choose(id)=>self.choose_calendars(id),
            SaveSelection=>if let crate::app::Page::Choose(id)=self.page
                &&let Some(a)=self.account(id){
                self.launch(ctx,Action::Refresh(a.clone(),self.selected.clone()),true);
            }
            SwitchSource(id,value)=>if value{
                if self.selected.len()>=50&&!self.selected.contains(&id){return Err("Select up to 50 calendars per account.")}
                self.selected.insert(id);
            }else{self.selected.remove(&id);},
            Progress(tag,text)=>if let Some(job)=self.job.as_mut()&&job.tag==tag&&!job.cancel.load(Ordering::Acquire){job.text=text;},
            Cancel=>{
                self.queue.clear();
                if let Some(job)=&mut self.job{
                    job.cancel.store(true,Ordering::Release);job.text="Stopping after the current request…".into();
                }
            }
            SyncResult(tag,id,outcome)=>self.finish(ctx,tag,id,outcome),
            _=>unreachable!()
        }
        Ok(())
    }
}
